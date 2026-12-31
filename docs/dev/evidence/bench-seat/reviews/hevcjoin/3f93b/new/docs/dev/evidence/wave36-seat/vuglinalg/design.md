# VUGLINALGSPARSE (ledger SR1324; plan arc A2; owed VUG-GEOM-LINALG-SPARSE) — design

Executor vuglinalg, worktree /home/user/exec/vuglinalg, branch exec-rmbp-vuglinalg, cut 99a98dab6 (measured:
`git log --oneline -1` = 99a98dab6, `git status --short | wc -l` = 0).

## ALIGN

(a) CODEX handler: **Vug** (docs/CODEX.md §2, "3D — CAD viewing, editing, and CAM/Slicing"; §5 "Vug renders the model and
calculates the toolpath"). This arc serves Peter's 2026-12-03 request ("add materials analysis so that designs can be
tested in software"): the sparse symmetric solver every analysis study (plan §3.2, fea_core A5) runs on. Seam:
`shared-core`.

(b) BP-shape-2 / BP-handlers-4 / R104: the capability lives in ONE no_std + alloc core, **`geom_core::linalg`**
(`unaos/libs/cad/geom_core/src/linalg.rs`; geom_core is `#![no_std]` + `#![forbid(unsafe_code)]`, lib.rs:20-21, libm its
only dep, Cargo.toml:12). Nothing is added to a face, a handler, a vessel or the kernel. The two callers, both through
fea_core (A3 / A5) and the face core vugface_core (F1 / F2 / F4), never by a face's own code:
- host face `vessels/vug-view` -> vugface_core -> fea_core -> `SymCsr::from_triplets` (assemble K from element
  triplets), then `EnvelopeFactor::factor` + `EnvelopeFactor::solve` (small parts, the benchmarks) or `solve_pcg` (past
  the envelope's reach), each with the face's byte budget;
- UnaOS face `unaos/crates/user-vug` (once F2 gives it alloc and links vugface_core) -> the SAME calls, with the budget
  F2 measures from the ring-3 heap.
What each face shows (drawn once by vugface_core, identical on both): the road used, `Solution::residual` (the achieved
relative residual) and `Solution::iterations`, and a refusal by its name and fields — `TooLarge { n, bytes, budget }`,
`NotConverged { iterations, residual }`, `NotPositiveDefinite { pivot, value }` (fea_core maps the pivot to its node and
DOF: a rigid mode its support check missed), `Indefinite`, `IcBreakdown`. No line of this arc lands outside the core except
its tests, the README row, the ledger row and the evidence copy. No face code (this is not a face arc).

(c) Rows kept, each checked against the diff:
- BP-shape-2 (one no_std core both rings link): the code goes only into geom_core, already the core every CAD core takes
  by path; no new crate, no root Cargo.toml / Cargo.lock change, no kernel Cargo.toml change (the kernel does not link
  geom_core at the cut: `grep -n geom_core unaos/crates/kernel/Cargo.toml` is empty).
- BP-handlers-4 (host handler and on-UnaOS face share ONE core): kept by (b); no private stand-in anywhere.
- BP-vug-1 (f64 geometry): every value is f64; no f32.
- BP-vug-2 (one Tol): the core carries NO epsilon of its own. The pivot tests are `d > 0` and finiteness (the existing
  `factor_by` rule, linalg.rs:147), the curvature test is `pᵀAp > 0`; the PCG stop is a dimensionless relative residual
  given by the CALLER in `Pcg { rel_tol, max_iter, .. }`. It is not a length or an angle, so it is not a `Tol` field;
  no comparison in the arc is a geometric one.
- BP-vug-4 (pure core): value in, `Result<_, SolveRefusal>` out; no I/O, no clock, no hash, alloc only; never a panic
  (every index the code reads is validated at assembly; SymCsr's fields are private so the invariants hold).
- BP-vug-3, -5, -6, -7: untouched by the diff (no Make, scan, format or Vein code).
- vug.md: NO blueprint invariant is new (the arc extends an existing core inside BP-vug-1/2/4), so vug.md is NOT edited
  (the brief's rule). The VUG-GEOM row's "owed VUG-GEOM-LINALG-SPARSE (a true sparse Cholesky past the envelope: a
  fill-reducing ordering, a symbolic factor, supernodes ...)" stays true as written: this arc builds RCM + the envelope +
  PCG, not the supernodal factor; the ledger row says so. (If the seat wants the BUILT clause recorded in that row, the
  edit is one exact-substring insert before "VUG-GEOM-LINALG-SPARSE (a true sparse"; I do not make it without the word.)

(d) LAWS governing the arc: §3 (one arc, commit on the executor branch, never stash / rewrite, ledgers: one row at the end of
the table), §4 (Opus executor, builds and proves its own fixture, no battery), §5 (verification from execution: go-red by
mutation, a pipe launders the verdict: `> log; echo rc=$?`, count before "all"), §8 R131 (this design before the code),
§3 Dependencies / R83 (no new dependency: built in UnaOS), §3 Licence (LGPL-3.0-or-later header as the file has).
HEAD rules 18 (this block), 19 (`./arroyo gates` before the commit), 20 (ledger row shape), 21 (no exec-branches.txt).

## Measured at the cut (99a98dab6)

- `unaos/libs/cad/geom_core/src/linalg.rs`, 215 lines: `jacobi_sym` (:28), `cholesky_solve` (:107, the all-zero profile),
  `cholesky_profile` (:122) + `cholesky_substitute` (:131), the ONE private loop pair `factor_by` (:141) / `substitute_by`
  (:167) reading the envelope through `first: impl Fn(usize) -> usize`, both indexing a DENSE row-major `m · m` slice
  (`a[i * m + k]`), `SplitMix64` (:187). `factor_by` returns `bool` (no pivot named).
- Callers of the loop pair: sketch_core solve.rs:155 (`cholesky_solve` via sketch_core linalg.rs:119 re-export), scan_core
  pose.rs:536 (`cholesky_solve`), scan_core graph.rs:36 (`cholesky_profile`, `cholesky_substitute`, `cholesky_solve`),
  photo_core / scan_core fit.rs (`jacobi_sym`, `SplitMix64`, unaffected).
- `unaos/libs/cad/geom_core/tests/linalg.rs` (197 lines, 5 tests) holds the dense / envelope tests, including
  `cholesky_profile_keeps_the_envelope` asserting the all-zero profile is `cholesky_solve` bit for bit.
- No sparse type, no ordering, no iterative solver anywhere under `unaos/libs/cad` (content search for `csr`, `Csr`,
  `cuthill`, `conjugate`, `pcg`, case-insensitive: 4 hits, all quaternion `conjugate()` — quat.rs:49, transform.rs:47,
  scan_core graph.rs:121, tests/prop.rs:40; no solver; the plan's §3.0 row says the same).
- Baseline before any edit: `cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p scan_core -p
  photo_core` (the crate I touch and every crate that calls its linalg) — counts in the hand-back and the evidence dir.

## The mechanism I extend, and what I will not duplicate

1. **The one Cholesky loop.** `factor_by` / `substitute_by` gain ONE more accessor, `at: impl Fn(usize, usize) -> usize`
   (the slice position of entry (i, k)), and `factor_by` returns `Result<(), (usize, f64)>` (the failing pivot and its
   value) instead of `bool`. The dense callers pass `|i, k| i * m + k` and map `Err` to `false`: `cholesky_solve`,
   `cholesky_profile`, `cholesky_substitute` keep their signatures, contracts and bits (the same flops in the same order;
   an index function changes no arithmetic). The sparse envelope road passes the PACKED envelope accessor
   `|i, k| start[i] + k - first[i]`, so its storage is the profile (Σ (i - first[i] + 1) values), not m · m. That IS the
   existing `cholesky_profile` mechanism over packed storage: no second Cholesky loop is written. (Calling
   `cholesky_profile` itself on a dense m · m buffer would cost 8 m² bytes — 800 MB at 10,000 DOF — and defeat the
   budget; the packed accessor is why the loop takes `at`.) The 3x3 block-Jacobi blocks factor and apply through the
   same pair with the dense accessor on a 9-value slice.
2. **Not duplicated:** no second Cholesky, no second triangular solve, no private splitmix (the tests' shuffles use
   `SplitMix64`), no private eigen (the closed-form condition numbers that need an eigenvalue of a 3x3 use `jacobi_sym`).
3. **New, because nothing does it today:** CSR assembly from triplets, reverse Cuthill-McKee, the scatter into the packed
   envelope, SpMV, PCG, the 3x3 block-Jacobi and IC(0) preconditioners. IC(0) is an INCOMPLETE factor on the CSR pattern
   (it drops fill), a different algorithm from the envelope Cholesky, so it has its own loop and its own CSR triangular
   solves.

Data and locks: none shared; every fn is pure over its arguments; no static, no interior mutability.

## Files and the shape of each change

1. `unaos/libs/cad/geom_core/src/linalg.rs` (215 -> about 900 lines, under the 1,500 cap, so no linalg/ siblings):
   - CHARTER doc lines extended with the sparse roads (one bullet each).
   - `factor_by` / `substitute_by`: + `at` accessor; `factor_by` -> `Result<(), (usize, f64)>`; the three dense callers
     pass `|i, k| i * m + k`.
   - `pub enum SolveRefusal` (`#[derive(Clone, Debug, PartialEq)]`):
     `NotPositiveDefinite { pivot: usize, value: f64 }` (envelope pivot or a 3x3 diagonal block's pivot, the ORIGINAL row
     index; a diagonal block of an SPD matrix is SPD, so the name is true there too),
     `Indefinite { iteration: usize, curvature: f64 }` (PCG met pᵀAp <= 0 or NaN: proof A is not positive definite),
     `IcBreakdown { pivot: usize, value: f64 }` (IC(0) met a non-positive pivot; this does NOT prove A indefinite, so it
     is its own name and the caller can take block-Jacobi; no silent diagonal shift),
     `NotConverged { iterations: usize, residual: f64 }` (the TRUE relative residual at the last iterate),
     `TooLarge { n: usize, bytes: usize, budget: usize }`,
     `OutOfRange { entry: usize, row: usize, col: usize, n: usize }` (a triplet index >= n),
     `Lower { entry: usize, row: usize, col: usize }` (a triplet with row > col: the input is the UPPER triangle, so a
     full-matrix caller can never double an off-diagonal silently),
     `NonFinite { what: &'static str, index: usize }` ("triplet" / "rhs"),
     `Dimension { what: &'static str, expected: usize, got: usize }` (rhs / x / perm lengths),
     `BlockSize { n: usize }` (block-Jacobi on n not a multiple of 3),
     `Parameter { name: &'static str }` (`rel_tol` not finite and > 0).
   - `pub struct SymCsr { n, row_start: Vec<usize>, col: Vec<usize>, val: Vec<f64> }` (private fields): the UPPER
     triangle incl. the diagonal in CSR, columns ascending per row, the diagonal ALWAYS the row's first entry (an
     absent diagonal is stored as an explicit 0.0, so a missing one refuses as a 0 pivot, never an index error).
     `pub fn from_triplets(n, &[(usize, usize, f64)], budget) -> Result<SymCsr, SolveRefusal>`: validate every
     triplet first (OutOfRange / Lower / NonFinite by entry index), then the byte bound
     8 · (2t + 2(n + 1) + 2(t + n)) checked against the budget BEFORE any allocation, then two stable counting sorts (by
     column, then by row: an LSD radix, O(t + n), no comparison sort, no hash), duplicates summed in INPUT order (so the
     bits are a function of the input sequence only), allocated to the exact count. Accessors `n()`, `nnz()`,
     `row(i) -> (&[usize], &[f64])`, `mul(&self, x, y) -> Result<(), SolveRefusal>` (y = A x, both triangles from the
     upper storage, Dimension-checked, no allocation).
   - `pub fn rcm(a: &SymCsr, budget) -> Result<Vec<usize>, SolveRefusal>`: `perm[new] = old`. George & Liu (1981,
     "Computer Solution of Large Sparse Positive Definite Systems", §4.3 RCM, §4.3.2 the George-Liu pseudo-peripheral
     node finder): components taken in order of their lowest unnumbered index; the start is the pseudo-peripheral node
     found from that index (BFS level structures, the minimum-degree node of the last level, ties to the lower index,
     repeated while the eccentricity grows); Cuthill-McKee BFS numbering each node's unnumbered neighbours by
     (degree, index) ascending (an in-place insertion sort on the appended run: no allocation); the whole order reversed.
     Bytes 8 · (n + 1 + 2·offdiag + 3n) (adjacency, queue, stamp, perm) checked first.
   - `pub fn profile(a: &SymCsr, perm: Option<&[usize]>, budget) -> Result<usize, SolveRefusal>`: the envelope size
     Σ_i (i - f_i) in the given order (George & Liu §4.1 |Env(A)|), Dimension-checked perm (and a non-permutation refuses
     `Dimension { what: "perm" ... }` by its repeated index — the exact name fixed in code, in the hand-back).
   - `pub struct EnvelopeFactor { n, perm, inv, first, start, l, bytes }`:
     `pub fn factor(a: &SymCsr, budget) -> Result<EnvelopeFactor, SolveRefusal>`: stage 1 = `rcm` (its bytes checked
     before its allocations); stage 2 = `first` from a scatter of the stored entries through `inv`, the packed size
     computed from `first`, and 8 · (perm + inv + first + start + profile + n) checked against the budget BEFORE `l` is
     allocated; `l` filled by the scatter; `factor_by(&mut l, n, |i| first[i], |i, k| start[i] + k - first[i])`; a failed
     pivot j refuses `NotPositiveDefinite { pivot: perm[j], value }`. `bytes()` = the peak the call allowed itself
     (max of the two stages), `profile()` = Σ (i - first[i]).
     `pub fn solve(&self, a: &SymCsr, b: &[f64], budget) -> Result<Solution, SolveRefusal>`: permute b, `substitute_by`
     with the same accessor, un-permute, then the TRUE relative residual ‖b − A x‖₂ / ‖b‖₂ (0 for b = 0) by `mul`;
     3n f64 checked before allocating.
   - `pub enum Precond { Jacobi3, Ic0 }`; `pub struct Pcg { pub precond: Precond, pub rel_tol: f64, pub max_iter: usize }`;
     `pub struct Solution { pub x: Vec<f64>, pub iterations: usize, pub residual: f64, pub bytes: usize }`.
     `pub fn solve_pcg(a: &SymCsr, b: &[f64], p: &Pcg, budget) -> Result<Solution, SolveRefusal>`: Saad, "Iterative
     Methods for Sparse Linear Systems" 2nd ed., Alg. 9.1 (PCG), x0 = 0; bytes 8 · (5n + 3n) for Jacobi3 (nine values per
     3x3 block) or 8 · (5n + nnz) for IC(0), checked before allocating. Jacobi3: each 3x3 diagonal block (from the
     stored upper entries inside the block) factored by `factor_by` (dense accessor), applied by `substitute_by`. IC(0)
     (Saad §10.3.2, the zero-fill incomplete Cholesky): A ≈ UᵀU on the stored upper pattern, right-looking by rows, an
     update (j, l) kept only where (j, l) is stored (binary search in row j's sorted columns); applied as Uᵀy = r then
     U z = y on the CSR rows. Stop: when the recursive ‖r‖₂ <= rel_tol ‖b‖₂ the TRUE residual is recomputed; if it holds
     the solve returns it, else r is replaced by the true residual and the recurrences restart (no drift past the stop);
     at max_iter it refuses `NotConverged { iterations, residual }` with the true residual — never a partial field.
     Every dot product sums in index order: same input, same bits.
2. `unaos/libs/cad/geom_core/tests/sparse.rs` (new; tests/linalg.rs is NOT touched, so every existing geom_core test is
   unchanged by construction). Each test states its reference and source in its comment and the tolerance it meets
   (measured, then pinned) — the numbers go in the hand-back's tolerance table:
   - `triplets_sum_duplicates_and_refuse_by_name`: an assembly of 1D two-node bar elements (k = [[1,-1],[-1,1]] per
     element) whose duplicates sum to the closed-form tridiagonal [2, -1] exactly (bit equality: 1+1 is exact); explicit
     absent diagonal stored as 0.0; refusals OutOfRange / Lower / NonFinite by entry index; `mul` against a dense
     product computed by the test.
   - `poisson_2d_manufactured_both_roads`: the 5-point Laplacian (4 on the diagonal, -1 to each neighbour, Dirichlet)
     on a k x k interior grid (k = 30, n = 900), b computed by the TEST from the stencil (not by `mul`) for
     x* = sin(πx)·sin(πy)·eˣ at the nodes; envelope, PCG Jacobi3 and PCG IC(0) each: returned residual <= rel_tol (1e-12)
     for PCG and pinned for the envelope; forward error ‖x − x*‖₂/‖x*‖₂ <= κ₂ · residual (Golub & Van Loan, "Matrix
     Computations" 4th ed. §2.6.2) with κ₂ = cot²(πh/2), h = 1/(k+1), the closed-form 5-point spectrum (LeVeque,
     "Finite Difference Methods for ODEs and PDEs" §3.4: λ_pq = 4 − 2cos(pπh) − 2cos(qπh)), and the measured error
     pinned.
   - `poisson_3d_manufactured_both_roads`: the 7-point Laplacian on k³ (k = 12, n = 1728), the same three roads, κ₂ =
     (6 − 6cos(πh)) / (6 − 6cos(kπh)) closed form, the same assertions.
   - `pcg_and_envelope_agree_on_three_dof_nodes`: K = L₃ ⊗ D on the k = 8 grid (n = 1536), D a fixed SPD 3x3 (3 DOF per
     node, the elasticity block shape), κ(K) = κ(L₃) · κ(D) (Kronecker spectrum, Horn & Johnson "Topics in Matrix
     Analysis" Thm 4.2.12; D's eigenvalues by `jacobi_sym`); PCG (both preconditioners) and the envelope agree to the
     measured and pinned relative difference (the plan's target 1e-10), and each meets its residual.
   - `indefinite_refuses_by_name`: A = [[I₃, 2I₃], [2I₃, I₃]] (eigenvalues 3 and −1, closed form): the envelope refuses
     `NotPositiveDefinite` with value −3 (1 − 2²/1) at the pinned pivot; IC(0) refuses `IcBreakdown { pivot: 3, value: −3 }`
     (closed form: u₀₃ = 2, a₃₃ − 4); PCG Jacobi3 (the blocks are I, so M = I) with b the −1 eigenvector (1,1,1,−1,−1,−1)
     refuses `Indefinite { iteration: 0, curvature: −6 }` (closed form: bᵀAb = −‖b‖² = −6); a negative diagonal block
     refuses Jacobi3 `NotPositiveDefinite` by its pivot; the shifted 2D Poisson (A − I, diagonal 3 > 0, λ_min < 0 by the
     closed form) refuses the envelope by name.
   - `rcm_profile_beats_natural_on_a_3d_grid`: the 7-point k³ grid (k = 10) in lexicographic order: the natural profile
     equals the closed form k⁴(k−1) + k²(k−1) + (k−1) (computed by hand from first[i] = i − k² / i − k / i − 1); the RCM
     profile is strictly smaller; both printed, plus the profile of a SplitMix64-shuffled numbering and RCM from that
     shuffle (printed); `rcm` returns a permutation.
   - `same_bits_every_run`: each road solved twice from a fresh assembly: x bit-identical, iterations and residual equal.
   - `bad_parameters_and_dimensions_refuse`: rel_tol 0 / NaN, b of the wrong length, Jacobi3 on n = 4 (`BlockSize`),
     b with a NaN (`NonFinite { what: "rhs" }`), n = 0 and b = 0 return x = 0 with residual 0.
3. `unaos/libs/cad/geom_core/tests/sparse_budget.rs` (new, its own test binary because it installs a counting
   `#[global_allocator]` — the precedent is `unaos/libs/fs/unafs/tests/map_bench.rs:11-32`; the `unsafe impl GlobalAlloc`
   lives in the TEST crate, the library stays `forbid(unsafe_code)`). One #[test] (a global counter: no parallel test
   in that binary): for `from_triplets`, `EnvelopeFactor::factor`, `solve` and `solve_pcg` (both preconditioners): a call
   with budget = usize::MAX succeeds and its measured peak heap is <= its reported `bytes` (the bound is honest); a call
   with budget = bytes − 1 refuses `TooLarge { bytes, budget }` and its measured peak heap during the call is <= the
   budget (it refused before the allocation that would pass it; for the envelope's stage 2 the factor values are never
   allocated). Reference: the byte formulas above, stated in the test comment.
4. `unaos/libs/cad/README.md`: the geom_core row gains the clause (the sparse roads, SR1324).
5. `docs/dev/LEDGER.md`: ONE row SR1324 at the END of the table (after SR1296, line 2217): 7 cells, owner `rmbp (Vug)`,
   flies-on `host`, status `fixed-unflown — host cargo test; no face links it until A3 / F2`, evidence
   `docs/dev/evidence/wave36-seat/vuglinalg/`.
6. `docs/dev/evidence/wave36-seat/vuglinalg/`: design.md, the baseline / after test logs, the go-red logs, the
   no-default-features check and its go-red, the gates log, the ledger-check counts (.md / .txt).

NOT touched: brep_core, geom_core/src/intersect.rs, any other geom_core source file, tests/linalg.rs, Cargo.toml /
Cargo.lock (no dependency change), kernel / unaos/crates / handlers/vug / vessels/vug-view, docs/dev/exec-branches.txt,
vug.md (see ALIGN c).

## Verification

- Before any edit: the baseline above. After: the same four crates, name sets identical apart from the added tests
  (diffed from the `test <name> ... ok` lines), plus `cargo test -p geom_core --test sparse -- --nocapture` for the printed
  profiles and measured errors.
- `cargo check -p geom_core --no-default-features` rc 0, go-red: a `std::vec::Vec` path planted in linalg.rs fails to
  resolve in the no_std crate (file restored byte-identical by sha256).
- One go-red by mutation per new test (each logged .txt, the file restored byte-identical by sha256): duplicate
  summation -> keep-last (triplets test red); `mul` drops the transpose half (both Poisson tests red); RCM returns the
  natural order (profile test red); the PCG stop compares without the true-residual recheck and reports the recursive
  residual + IC(0) update skipped (agreement / residual test red — the exact mutation chosen to red the agreement test is
  logged); the envelope pivot test `d > 0` -> `d >= 0` (indefinite test red on its pinned value); the budget check moved
  after the allocation (budget test red on its peak); a per-call counter added into x[0] (same-bits test red).
- `./arroyo gates` from unaos/ before the commit (GATES line, every red row named; deps is the known red at this base);
  `bash unaos/scripts/ledger-check.sh` before and after (RED counts stated; the row adds none).
- Deterministic: no HashMap, no address- or time-dependent value; every sort is a counting sort or an insertion sort with
  a total (degree, index) key.

## Not in this arc (the plan's NOT column)

No supernodal / multifrontal Cholesky, no nested dissection, no multigrid, no ordering for IC(0) (natural order), no
complex or unsymmetric matrices, no face code, no element code (A3), no mesh (A4).

## What the next arc in the lane (A3 FEA-ELEMENT, then A5 FEA-STATIC) gets from this

`SymCsr::from_triplets` to assemble K from element stiffness triplets (the upper triangle; 3 DOF per node so Jacobi3
applies when DOFs are numbered node-major), `EnvelopeFactor` for the benchmarks (exact to rounding; a 0 pivot names the
unconstrained DOF), `solve_pcg` past the envelope, `Solution::residual` for its own reaction-balance check, and the byte
budget threaded from the face. A5 also needs `mul` for reactions R = K_full u − f.

## MEASURE (the seat, verbatim first line) and how each condition was built

MEASURE: PASS — SR1324 extends geom_core::linalg with a symmetric CSR assembled from upper-triangle triplets, reverse Cuthill-McKee, an envelope Cholesky that reuses the one existing factor / substitute loop pair over packed storage, and preconditioned CG with 3x3 block-Jacobi and IC(0), every road returning its true residual, checking a caller's byte budget before allocating and refusing by name; tested on manufactured Poisson problems with closed-form condition numbers, with the dense callers' bits unchanged.

- (a) tests/dense_bits.rs pins the bit patterns of `cholesky_solve` and `cholesky_profile` (x and L) on two fixed matrices, captured at 99a98dab6 before `factor_by` changed: the 6x6 in the tree before the edit (dense-bits-capture-at-cut.txt), the 16x16 from a scratch copy of geom_core built from `git show 99a98dab6:` sources (dense-bits-capture16-at-cut.txt). The 16x16 was added because the 6x6 survives `s / l` -> `s * (1 / l)` (gored/dense-loop-reordered-NOT-RED-kept.txt and the measured coincidence); gored/dense-div-as-reciprocal.txt is its go-red.
- (b) `SymCsr::from_full_triplets(n, triplets, rel_tol, budget)` keeps the upper half and refuses `Asymmetric { row, col, upper, lower }`; test `full_triplets_keep_the_upper_and_refuse_asymmetry`.
- (c) docs/dev/blueprint/vug.md VUG-GEOM row: one exact-substring insert before "VUG-GEOM-LINALG-SPARSE (a true sparse".
- (d) sparse-measure.txt prints every road's iterations, residual, forward error and the Golub-Van Loan bound.
- (e) LEDGER row SR1324 in the rule-20 shape; docs/dev/exec-branches.txt untouched.
- Beyond the passed text, named: `SymCsr::assembly_bytes` is public (the bound the budget test reads), refusals `NotPermutation`, `Asymmetric` and `Dimension { what: "matrix" }` were added; `EnvelopeFactor::solve` budgets 3n values and measures 2n (an upper bound, kept as designed).
