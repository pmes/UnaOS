# VUGFEASTREAM (SR1342): measured results

MEASURE: PASS (the seat's line, its two pin rulings and its seven conditions are in the commit body). Cut 629f6cd40, branch
exec-rmbp-vugfeastream. Units bytes (B), seconds (s); every timing is the DEV profile (as `cargo test` builds it) on a
4-core machine shared with other executors, so a time is a scale, not a pin. Sources: `probe-*.txt` (the design probe and,
for the after columns marked "probe", the same probe linked to this arc's code; its source is `probe-src.txt`), the after
runs `after-cargo-test-A.txt` (with `--nocapture`, the source of every table printed by a test), `-B`, `-C`.

## 1. The suites

`cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p volmesh_core -p
material_core -p fea_core`, the DEFAULT thread count.

| run | tree | rc | result lines | passed / failed / ignored | names vs the baseline |
|---|---|---|---|---|---|
| baseline (629f6cd40) | the cut | 0 | 78 | 259 / 0 / 0 | — |
| A (`-- --nocapture`, the tables) | before the sparse_parts_bytes fix below | 0 | 84 | 271 / 0 / 0 | every baseline name present (one `ok` line interleaved with printed output), 12 added |
| B, C | the same tree, captured output | 101 | 84 | 270 / 1 / 0 | the one red: geom_core sparse_parts_bytes |
| D, E, F | the committed tree but for the solve.rs line below | 0, 0, 0 | 84 | 271 / 0 / 0 each | 0 missing, 12 added, each run |
| G, H, I (`-p fea_core`) | THE COMMITTED TREE | 0, 0, 0 | 37 | 66 / 0 / 0 each | every name in run D's set |

B and C's red was this arc's own TEST defect, not the code's: under the harness's output capture, sparse_parts_bytes'
`println!` (then before its final `CUR == base` assert) allocated the capture buffer, 72 bytes that outlive the drop it
was measuring (13,355 vs 13,283); with `--nocapture` (run A) nothing is buffered. The print now comes after the last
assert; every assertion is unchanged. After D, E, F one line of src/solve.rs changed (an impossible `from_parts` refusal inside
`constrained` passed through by its own name instead of as `TooLarge`), so fea_core ran three more times on the committed
tree (G, H, I; geom_core and the five other crates are byte-identical to D, E, F's tree). Added (12): geom_core sparse_parts (3),
sparse_parts_bytes (1); fea_core stream_identity (3), stream_peak (1), auto_road (2), precond (2). The largest fea_core
binaries in run D: precond 67.0 s, estimate_reference 49.4 s, kirsch 42.9 s, effectivity 37.5 s, cantilever_study 32.2 s.

## 2. The assembly (FEA-ASSEMBLY-STREAM)

Heap peak of `assemble` by a counting global allocator (before: probe-asm.txt at the cut; after: tests/stream_peak.rs).
Matrix = `SymCsr::csr_bytes(n, nnz)` = (n + 1) 8 + 16 nnz.

| mesh | DOF | stored entries | matrix | before: heap peak (x matrix) | before: accounted | after: heap peak = `Assembled.bytes` (x matrix) | time before / after (s, probe / test) |
|---|---|---|---|---|---|---|---|
| cantilever h 3.333 T10 | 17,568 | 653,706 | 10,599,848 | 168,771,752 (15.92) | 240,884,384 | 10,607,048 (1.0007) | 2.375 / 0.605 |
| cantilever h 3.333 T4 | 2,790 | 49,914 | 820,952 | 27,195,128 (33.13) | 38,540,192 | 822,104 (1.0014) | 0.198 / 0.045 |
| Kirsch uniform h 3.93 | 49,167 | 1,695,249 | 27,517,328 | 405,108,224 (14.72) | 578,570,720 | 27,524,528 (1.0003) | 5.894 / 1.527 |
| Kirsch graded n 16 | 12,420 | 418,365 | 6,793,208 | 98,391,608 (14.48) | 140,546,912 | 6,800,408 (1.0011) | 1.208 / 0.381 |
| Lamé h 2.5 | 9,801 | 373,572 | 6,055,568 | 98,522,576 (16.27) | 140,595,296 | 6,062,768 (1.0012) | 1.402 / 0.445 |

Target "peak <= 1.5 x the matrix": MET at 1.0003-1.0014 (the excess is one element matrix, (3m)² values). The heap peak
equals the accounted `Assembled.bytes` exactly on all five. A refusal one byte short names that figure and allocates no
more than its budget; below the pattern's index arrays it allocates nothing (stream_peak.rs).

Bit identity (tests/stream_identity.rs): K's columns and value BITS equal SR1330's triplet road (rebuilt in the test from
`stiffness` + `from_full_triplets`) on nine meshes — cantilever h 10 / 5 / 3.333 (T10) and 3.333 (T4), Kirsch h 7.86 /
3.93 / graded n 16, Lamé h 5 / 2.5 — 0 differing rows, 0 differing values, 0 stored -0.0; and on a T10 among fourteen nodes
whose four unused nodes keep a lone +0.0 diagonal. The displacement of six studies on the envelope and block-Jacobi roads
equals the cut's bit for bit (FNV-1a 64; probe-sums.txt): cantilever h 10, h 5, h 5 T4, Lamé h 5, Kirsch h 7.86, and the
rigidly rotated Lamé h 5 (every roller frame oblique, so the constrained system's in-place build is held on rotated
frames too).

## 3. The Auto road (B)

tests/auto_road.rs, the cantilever h 5 (5,043 DOF): envelope road peak 11,624,952; PCG (IC(0)) road peak 7,680,616; the
envelope solve's three vectors 121,032.

| budget | road | `Cost.bytes` |
|---|---|---|
| 11,624,952 (the envelope road's peak) | Envelope | 11,624,952 (the boundary admits it) |
| 11,624,951 (1 short) | Pcg | 11,503,920 (the factor attempt counted) |
| 11,564,436 (60,516 short) | Pcg | 11,503,920 |
| 11,503,920 (121,032 short: the factor fits, its vectors do not) | Pcg | 11,503,920 |
| 7,680,615 (PCG road, 1 short) | TooLarge naming 7,680,616 | — |

THE DEFECT (found by the design's measure, masked until now by the assembly's peak): the cut counted the envelope FACTOR
but not the three n-vectors its solve then needs, so a budget inside those 121,032 bytes chose the envelope and the study
refused TooLarge instead of taking PCG; go-red 3 (the cut's rule restored) turns the first row above into `TooLarge`.
Measuring it found a second misreport on the same path: the envelope solve's refusal named the held matrices plus the
vectors only (6,105,400 bytes "past" a budget of 11,624,951); it now names the whole stage (11,624,952; go-red 3b).

## 4. The preconditioner and the stall (FEA-PCG-STALL)

The four larger systems (probe-pcg.txt, at the cut, the constrained system replicated; dev profile, stop 1e-9, time
includes setup):

| system | DOF | block-Jacobi it / s | IC(0) natural it / s | IC(0) after RCM it / s | IC(0) breakdown | preconditioner bytes block-Jacobi / IC(0) |
|---|---|---|---|---|---|---|
| cantilever h 3.333 | 17,568 | 1,747 / 24.26 | 559 / 17.98 | 389 / 11.11 | none | 0.42 MB / 5.13 MB |
| Lamé h 2.5 | 9,801 | 406 / 2.34 | 127 / 2.64 | 96 / 1.90 | none | 0.24 / 2.72 |
| Kirsch graded n 16 | 12,420 | 806 / 5.55 | 216 / 3.56 | 199 / 2.95 | none | 0.30 / 2.60 |
| Kirsch uniform h 3.93 | 49,167 | 1,184 / 30.79 | 355 / 22.51 | 271 / 17.02 | none | 1.18 / 10.73 |

On the real study path (tests/precond.rs, after; each against the envelope at the suite's own pin):

| system | DOF | block-Jacobi it / ms | true residual | study bytes | vs envelope | IC(0)+RCM it / ms | true residual | study bytes | vs envelope | pin |
|---|---|---|---|---|---|---|---|---|---|---|
| cantilever h 5 | 5,043 | 1,055 / 3,038 | 7.35e-10 | 6,307,120 | 7.11e-12 | 227 / 1,874 | 6.22e-10 | 7,680,616 | 5.43e-12 | 5e-10 |
| Kirsch h 7.86 | 12,366 | 785 / 6,377 | 9.59e-10 | 12,964,256 | 7.06e-11 | 205 / 4,322 | 9.66e-10 | 15,394,864 | 8.07e-11 | 1e-9 |
| Kirsch graded n 16 | 12,420 | 806 / 4,768 | 9.87e-10 | 12,888,352 | 7.75e-11 | 214 / 3,366 | 8.82e-10 | 15,290,080 | 5.25e-11 | 1e-9 |
| Lamé h 2.5 | 9,801 | 406 / 2,795 | 9.67e-10 | 12,209,968 | 2.00e-10 | 97 / 2,316 | 9.32e-10 | 14,777,512 | 1.49e-10 | 1e-9 |

Why SR1333 did not take IC(0): it never broke down, but in natural order its setup and apply made it slower than
block-Jacobi on Lamé and only 1.3-1.6x faster elsewhere, at 10-12x the preconditioner's bytes; after RCM it is 4.0-4.5x
fewer iterations and 1.2-2.2x faster on all four. Not uniformly better (memory), hence `Study::precond`, default IC(0),
block-Jacobi the lean choice (SR1333's road bit for bit). A breakdown is refused by name, never shifted: geom_core's suite
provokes it on Kershaw's SPD matrix (1978; IC(0) pivot -5.00000000000001 at row 3, the envelope residual 2.59e-15), no
benchmark study reaches it, and the face shows the Display line verbatim: "Solve: IcBreakdown: the incomplete Cholesky
preconditioner met the pivot -5 at row 3 (it can on a sound body); set the study's preconditioner to Jacobi3".

THE STALL is the problem's rounding floor, the same for every road: cantilever h 3.333 eps ||Kc||₂ ||u|| / ||f|| =
6.77e-10 (||Kc||₂ 5.37e6; cond₂ 1.56e7, eps cond₂ 3.46e-9); the envelope's own true residual there 7.93e-10; asked for
1e-10, block-Jacobi stops at 1.16e-10 after 3,494 iterations, IC(0) 1.62e-10, IC(0) + RCM 1.42e-10. On Lamé h 2.5 /
graded n 16 / Kirsch h 3.93 the floor is 2.6e-13 / 3.4e-12 / 2.2e-12 and every road reaches 1e-11. The stop is already
on the true residual (geom_core `solve_pcg` recomputes and restarts; fea_core recomputes after either road); no core
constant, the caller's tolerance stays (default 1e-9, its doc now states this floor).

## 5. What a study costs now (F4 will show this; the UnaOS line is the leanest road)

Whole-study `Cost.bytes` and the counting allocator's heap peak of `run` (probe-peaks.txt, linked to this arc's code),
on the leanest road (PCG + block-Jacobi), on PCG with the default preconditioner, and on the default study (Auto with an
unlimited budget, which is the envelope). Before (SR1333 / SR1335 at the cut): the accounted bytes of the same study.

| study | DOF | before: accounted (any road) | PCG + block-Jacobi: Cost.bytes / heap / s | PCG + IC(0): Cost.bytes / heap / it / s | default (envelope): Cost.bytes / heap / s |
|---|---|---|---|---|---|
| cantilever h 10 | 819 | 8,692,448 | 876,784 / 954,043 / 0.33 | 1,060,504 / 1,144,315 / 99 / 0.20 | 1,250,784 / 1,308,387 / 0.10 |
| cantilever h 5 | 5,043 | 69,442,784 | 6,307,120 / 6,788,187 / 3.70 | 7,680,616 / 8,202,027 / 227 / 1.96 | 11,624,952 / 12,025,331 / 1.56 |
| cantilever h 3.333 | 17,568 | 240.9 MB | 22,121,008 / 23,802,632 / 19.34 | 26,968,048 / 28,790,216 / 390 / 16.04 | 63,132,576 / 64,533,112 / 26.93 |
| Kirsch h 7.86 | 12,366 | 141,839,456 | 12,964,256 / 14,149,366 / 7.02 | 15,394,864 / 16,678,902 / 205 / 5.43 | 40,349,504 / 41,336,758 / 18.23 |
| Kirsch h 5.24 | 27,441 | 320.6 MB | 29,146,256 / 31,778,617 / 18.46 | 34,646,512 / 37,498,401 / 239 / 13.25 | 118,398,744 / 120,592,049 / 89.21 |
| Kirsch h 3.93 | 49,167 | 578.6 MB | 52,507,616 / 57,226,471 / 42.01 | 62,446,072 / 67,558,263 / 275 / 24.34 | 277,612,440 / 281,544,623 / 233.74 |
| Kirsch graded n 16 | 12,420 | 140.5 MB | 12,888,352 / 14,077,388 / 7.31 | 15,290,080 / 16,578,476 / 214 / 5.13 | 38,448,824 / 39,439,140 / 13.48 |
| Lamé h 5 | 1,470 | 16,942,112 | 1,549,600 / 1,689,558 / 0.25 | 1,846,168 / 1,997,886 / 48 / 0.23 | 2,716,200 / 2,832,638 / 0.32 |
| Lamé h 2.5 | 9,801 | 140.6 MB | 12,209,968 / 13,148,337 / 3.89 | 14,777,512 / 15,794,289 / 97 / 3.61 | 39,748,776 / 40,530,329 / 20.37 |

SR1335's three studies (estimate_cost.rs / stream_peak.rs): heap peak 48,955,952 -> 12,025,331 (cantilever h 5 envelope),
11,949,056 -> 2,832,638 (Lamé h 5 envelope), 100,046,752 -> 16,678,902 (Kirsch h 7.86 PCG, now IC(0)); `Cost.bytes`
69,442,784 / 16,942,112 / 141,839,456 -> 11,624,952 / 2,716,200 / 15,394,864. The heap stays a few percent above
`Cost.bytes` because the result's own vectors (Gauss points, recovered stress) are not budgeted, as before this arc.

The SR1333 / SR1335 / SR1336 benchmark cost lines re-run with this arc's code (each benchmark prints one through
`bench::timed`; after-cargo-test-A.txt):

| benchmark, h | DOF | road | PCG it before / after | true residual after | Cost.bytes before / after | ms before / after |
|---|---|---|---|---|---|---|
| cantilever 10 | 819 | envelope | 0 / 0 | 5.74e-11 | 8.7 MB / 1,250,784 | 90 / 130 |
| cantilever 10 | 819 | PCG | 526 / 99 | 7.99e-10 | 8.7 MB / 1,060,504 | 341 / 211 |
| cantilever 5 | 5,043 | envelope | 0 / 0 | 3.07e-10 | 69.4 MB / 11,624,952 | 2,447 / 1,504 |
| cantilever 5 | 5,043 | PCG | 1,055 / 227 | 6.22e-10 | 69.4 MB / 7,680,616 | 5,224 / 1,850 |
| cantilever 3.333 | 17,568 | envelope | 0 / 0 | 7.93e-10 | 240.9 MB / 63,132,576 | 28,521 / 18,762 |
| cantilever 3.333 | 17,568 | PCG | 1,747 / 390 | 6.73e-10 | 240.9 MB / 26,968,048 | 25,792 / 10,338 |
| gravity cantilever 3.333 | 17,568 | envelope | 0 / 0 | 1.97e-9 | 240.9 MB / 63,132,576 | 24,909 / 21,717 |
| hanging bar 5 | 5,043 | envelope | 0 / 0 | 2.02e-12 | 69.4 MB / 11,732,936 | 2,347 / 1,974 |
| Kirsch 7.86 | 12,366 | envelope | 0 / 0 | 1.46e-12 | 141.8 MB / 40,349,504 | 16,802 / 16,411 |
| Kirsch 7.86 | 12,366 | PCG | 785 / 205 | 9.66e-10 | 141.8 MB / 15,394,864 | 6,219 / 5,437 |
| Kirsch 5.24 | 27,441 | PCG | 963 / 239 | 8.92e-10 | 320.6 MB / 34,646,512 | 17,714 / 11,426 |
| Kirsch 3.93 | 49,167 | PCG | 1,184 / 275 | 8.96e-10 | 578.6 MB / 62,446,072 | 37,244 / 20,387 |
| Kirsch graded n 16 (SR1336) | 12,420 | PCG | 806 / 214 | 8.82e-10 | 140.5 MB / 15,290,080 | 6,179 / 3,458 |
| Lamé 5 | 1,470 | envelope | 0 / 0 | 5.88e-14 | 16.9 MB / 2,716,200 | 434 / 622 |
| Lamé 5 | 1,470 | PCG | 205 / 48 | 9.99e-10 | 16.9 MB / 1,846,168 | 323 / 432 |
| Lamé 2.5 | 9,801 | envelope | 0 / 0 | 3.25e-13 | 140.6 MB / 39,748,776 | 17,564 / 15,418 |

"before" is SR1333's / SR1336's results.md (PCG then block-Jacobi), "after" this arc's run A (PCG now IC(0) after RCM, the
default). Every SR1333 pin (tip ratios, Kt, Lamé ratios, balance, road agreement) holds unedited in runs A, B and C.

## 6. The two approved pin edits (seat ruling, MEASURE: PASS)

1. fea_core/tests/assembly.rs, the budget block of `refusals_by_name_before_any_answer` (was lines 90-105): BEFORE, the
   triplet buffer `tb = 12 x 144 x 24` refused at `tb - 1` and the CSR stage's `TooLarge { bytes: full.bytes - tb,
   budget: full.bytes - 1 - tb }` at `full.bytes - 1`; AFTER, `full.bytes` asserted equal to max(pattern stage, value
   stage) computed in the test from the mesh, `TooLarge { n, bytes: full.bytes, budget: full.bytes - 1 }` one byte short,
   assembled at `full.bytes`. Lines 1-89 unedited.
2. fea_core/tests/estimate_cost.rs line 83 (the design called it 189: that was a concatenated listing's numbering):
   BEFORE `assert_eq!(r.cost.bytes, accounted, ...)` (SR1333's 69,442,784 / 16,942,112 / 141,839,456); AFTER
   `assert!(r.cost.bytes < accounted)` and `assert_eq!(r.cost.bytes, now)` with `ACCOUNTED_NOW` = 11,624,952 / 2,716,200 /
   15,394,864. The heap-peak assert (`after <= before`) is unchanged.

## 7. Go-red by mutation (gored/*.txt: the mutation, the command, rc, sha256 before and after the restore)

| # | mutation | red test | rc |
|---|---|---|---|
| 1a | the diagonal slot started at -0.0 | stream_identity `unused_nodes_keep_a_lone_positive_zero_diagonal` ((0, 12, 12) differing) | 101 |
| 1b | the diagonal block's loop skipped | stream_identity `the_streamed_stiffness_is_the_triplet_stiffness_bit_for_bit` (1,638 differing values) | 101 |
| 2 | the value stage without the element matrix | stream_peak (heap 10,607,048 past the accounted 10,599,848) | 101 |
| 3 | Auto without the solve's vectors (the cut's rule) | auto_road `auto_takes_pcg_when_the_envelope_solve_vectors_do_not_fit` (TooLarge) | 101 |
| 3b | the envelope solve's refusal without the factor's bytes (the cut's figure) | auto_road `the_auto_boundary_is_exact_and_pcg_refuses_one_byte_short` ((6,105,400, ...)) | 101 |
| 4 | `Study::new`'s default back to block-Jacobi | precond (Jacobi3 vs Ic0) | 101 |
| 5 | `from_parts` without the ascending check | geom_core sparse_parts (a duplicate column accepted) | 101 |
| 6 | a `std::` path in fea_core / geom_core | `cargo check -p <crate> --no-default-features` (E0433) | 101 / 101 |

Every file restored byte-identical (the sha256 pair in each log).
