# VUGFEAESTIMATE (SR1335): measured results

MEASURE: PASS (the seat's line and its seven conditions are in design.md). Cut 2d2d5901b, branch exec-rmbp-vugfeaestimate,
two commits: (1) FEA-BALANCE-SELFEQ, (2) the estimate. Source of every number: `after-cargo-test.txt`, the run `cargo test
--offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p volmesh_core -p material_core
-p fea_core -- --nocapture --test-threads=1` on the commit-2 tree: rc 0, 72 test-result lines, **243 passed / 0 failed / 0
ignored** (baseline at the cut, `baseline-cargo-test.txt`: 63 lines, 228 / 0 / 0; every baseline name present after, 15
names added, all fea_core's; no SR1333 test file edited). The design's probe measurements (release, the cut's crates) are
`probe-1.txt`, `probe-2.txt`, `probe-3.txt`, its source `probe-src.txt`.

Machine: 4-core Xeon shared with other executors (load average 7.5 to 10.8 during the after run), rustc 1.101.0-nightly, the
DEV profile, one test thread. Wall time of the seven-crate run 8 m 26 s real (6 m 49 s user, compile included); the
fea_core binaries' own test time (the sum of their "finished in") **460.9 s = 7 m 41 s** (baseline at the cut, at lighter
load: 196.7 s). The largest binaries: kirsch (SR1333) 113.2 s, estimate_reference 104.0 s, cantilever_study (SR1333) 56.9 s, effectivity 49.9 s, roller_edge 37.7 s, gravity (SR1333) 37.5 s. No `#[ignore]`.
The estimate's cost in the dev profile was first dominated by the patch conditioning test's 10 x 10 `jacobi_sym` (about 9 ms
each: 14 s of a 27 s Kirsch h 5.24 study); a Gershgorin / trace(A⁻¹) certificate now proves the same inequality first and
leaves `jacobi_sym` to decide only when it cannot: the estimate's checksum on Kirsch h 5.24 is identical before and after
(`228bd1d750f4f9ae`, eta 2.48814415423685875e-1, patches 1417 / 157 / 0), the study 28.2 s -> 19.7 s (`timing-certificate.txt`).

Units mm-N-s-t (MPa); energy norm in sqrt(N mm). "Pinned" is the measured value with its margin.

## 1. FEA-BALANCE-SELFEQ (commit 1, `balance_selfeq.rs`, `effectivity.rs`)

The bar 10 x 10 x 100 (steel-s235) hung by a top traction equal to its weight, 3-2-1 point supports (T&G §97's own boundary
conditions). Before: refused `Unbalanced` force_rel 6.196 (h 10), 89.67 (h 5) (`probe-3.txt`). After (one scale Σ |f_i|):

| h | force_rel | moment_rel | max reaction / weight | mid-height sigma_zz / (rho g 50) − 1 |
|---|---|---|---|---|
| 10 | 2.14e-15 | 8.62e-16 | 5.74e-14 | +1.20e-14 |
| 5 | 3.06e-14 | 2.50e-15 | 1.04e-13 | +9.35e-14 |

Every SR1333 test passes unedited with the one scale (the loose-PCG refusal still reads force 7.77e-5, moment 1.48e-5).

## 2. Recovery: the recovered field BESIDE the reported average (the decision table)

| benchmark, sample | h | average (reported) | recovered (SPR) | better |
|---|---|---|---|---|
| (a) cantilever mid-span sigma_zz / 30 − 1 | 10 / 5 / 3.333 | +2.4591 / +0.2248 / +0.1132 % | −5.2861 / −0.4917 / −0.1215 % | average at all three |
| (c) Kirsch Kt / Heywood − 1 | 7.86 / 5.24 / 3.93 | −13.368 / −6.499 / −3.571 % | −8.027 / −3.391 / −1.123 % | recovered at all three |
| (d) Lamé hoop r_i | 10 / 5 / 2.5 | −4.6047 / −1.0912 / −0.4374 % | −8.9653 / −1.0452 / −0.0533 % | average at h 10 |
| (d) Lamé hoop r_o | 10 / 5 / 2.5 | −1.6754 / −0.3705 / −0.0528 % | −1.4031 / +0.3595 / +0.0785 % | average at h 5, 2.5 |
| (d) Lamé sigma_r r_i (−100) | 10 / 5 / 2.5 | −103.291 / −98.913 / −99.299 | −110.000 / −98.285 / −99.624 | mixed |
| (d) Lamé sigma_r r_o (0) | 10 / 5 / 2.5 | −0.204 / 0.325 / 0.051 | −0.199 / 0.171 / 0.050 | recovered |
| (e) hanging bar mid-height sigma_zz | 10 / 5 / 3.333 | +4.5e-8 / +3.3e-12 / −7.2e-14 | −2.6e-7 / −5.1e-13 / −1.3e-13 (probe) | mixed, rounding |
| (g) uniform stress, largest nodal error | 5 | 1.4e-13 (probe) | 8.70e-13 / T4 9.10e-14 / TI 3.62e-13 | rounding |

Neither field is no worse everywhere, so the average stays the REPORTED field (every SR1333 pin holds) and the recovered field
stands beside it with its own worst point, factor of safety and the peak gap (seat condition 1): Kirsch factor of safety
reported 0.88621 / 0.82480 / 0.77766, recovered 0.80767 / 0.77385 / 0.75088 (Heywood's 0.77501), peak gap +9.72 / +6.58 / +3.57 %;
cantilever peak gap +12.49 / −0.74 / −2.08 % (both at the clamp); Lamé +6.70 / +0.74 / +0.22 %. Owed FEA-FIELD-ONE.

## 3. Effectivity theta = eta / true

| case | h | eta | true | theta | relative estimate | relative true |
|---|---|---|---|---|---|---|
| Lamé, closed form (T&G §33) | 10 | 0.9223660 | 0.8936888 | 1.0321 | 7.4244e-2 | 7.1948e-2 |
| | 5 | 0.2904667 | 0.2849104 | 1.0195 | 2.3372e-2 | 2.2925e-2 |
| | 2.5 | 0.08741964 | 0.08913630 | 0.9807 | 7.0340e-3 | 7.1721e-3 |
| traction-hung bar (exact BC, field in the element space) | 10 / 5 | 1.29e-13 / 1.84e-13 of the energy norm | 1.81e-13 / 4.23e-13 of it | 0.712 / 0.434 (ratios of rounding) | | |
| roller-top hanging bar vs rho g z (SR1333 set-up) | 10 / 5 / 3.333 | 1.7489e-6 / 6.9739e-7 / 3.7739e-7 | 2.1805e-6 / 1.6230e-6 / 1.5198e-6 | 0.8021 / 0.4297 / 0.2483 | | |
| same, theta vs the finest mesh | 10 / 5 | | | 1.1185 / 1.2249 | | |
| cantilever vs the finest (h 3.333) | 10 / 5 | 0.59619 / 0.22567 | | 1.2222 / 1.1261 | 0.13299 / 0.050476 | |
| Kirsch vs the finest (h 3.93) | 7.86 / 5.24 | 0.57190 / 0.24881 | | 1.1415 / 1.3665 | 1.7869e-2 / 7.7745e-3 | |

Pinned band [0.9797, 1.0331] from the Lamé levels (+/- 1e-3). Evidence for that band: ONE case with a non-polynomial exact
field (Lamé); the traction-hung bar (seat condition 3) is in the T10 stress space, so its eta and true error are both rounding
(pinned below 1e-12 of the energy norm) and its theta is a ratio of rounding residues, not evidence of quality — said in the
test. The roller-top bar's true error floors in the top element layer (largest true-error element centroid z 97.50 / 98.75 /
97.50): the roller holds the top flat where the closed form bulges, a model difference the estimate does not see. Rates in h:
eta 1.6670, 1.7323; true 1.6493, 1.6764 (pinned +/- 1e-3). Literature: theta to 1 for SPR (measured within 2 % of 1 on Lamé,
approaching from above at h 10 / 5 and below at 2.5). A singular point defeats the bound (cantilever, printed).

Top-5 eta_e on Kirsch (owed FEA-ADAPT): every centroid within r 12.9 of the hole axis (hole r 10, plate 100) at all three
levels; pinned r <= 15.

## 4. Richardson

| quantity | levels | value | e | p | true / e |
|---|---|---|---|---|---|
| Lamé inner hoop mean (closed form 166.667) | 2.5 / 5 | 165.938 | 0.3512 | 2 (theory) | 2.0756 |
| | 2.5 / 5 / 10 | | 0.1806 | 2.7638 (observed) | 4.0364 |
| Lamé peak von Mises (233.333) | 2.5 / 5 / 10 | 234.58062 | 1.48130 (0.631 %) | 1.4504 | 0.8420 |
| Lamé factor of safety (1.00714) | 2.5 / 5 / 10 | 1.00179 | 0.00666 (0.665 %) | 1.3945 | 0.8044, not unconverged |
| cantilever tip mean vs Timoshenko 0.201560 | 3.333 / 5 | 0.199782 | 3.1099e-4 | 2 | 5.7167 |
| | 3.333 / 5 / 10 | | 3.4277e-4 | 1.8706 | 5.1868 (the 3D clamped limit, extrapolated 0.200125, is not the beam's) |
| cantilever peak von Mises, factor of safety | | | `OnSupport` at (10, 0, 3.333) | | `unconverged` true |
| cantilever peak displacement | 3.333 / 5 / 10 | 0.200352 | 3.48e-4 | 1.856 | |
| Kirsch factor of safety vs Heywood's 0.77501 | 3.93 / 7.86 (ratio 1.598) | 0.77766 | 0.06989 (8.99 %) | 2 | 0.0379, not unconverged |
| T4 Lamé factor of safety (deliberately coarse) | 2.5 / 5 | 1.06889 | 0.14314 (13.39 %) | 1 (T4) | `unconverged` true (threshold 10 %) |

Manufactured: q = 1 + 0.5 h² gives e = 0.5 exactly (two levels; three with r 1.5 then 2: 0.500000000000067, p 2.000000000000);
a cubic gives observed p 3.000000000000; an oscillating sequence keeps the theoretical p. Refusals: `NotSameStudy: the two
levels differ in loads` / `in order`; `NotRefined` at ratio 1 and 0.494 (below MIN_RATIO 1.3). Compared fields: material,
order, build, process, supports, loads.

## 5. Flags

MeshTooCoarse (a flag; defaults MIN_ACROSS 2, MIN_PER_QUARTER 4): per quarter turn read 2.000 / 3.000 / 4.000 on the Kirsch
hole, 2 / 4 / 7 (inner) and 4 / 7 / 13 (outer) on Lamé, exactly the mesher's pieces. At the defaults: Kirsch 6 / 6 / 5 flags
(five faces across the 2 mm thickness, have 1, plus the hole at h 7.86 / 5.24), Lamé h 10 five, h 5 / 2.5 none, bar h 10 six,
h 5 none. `unbounded` is true exactly when a flag is set (cantilever h 10 true, h 5 false).

Roller edges: trapezoid 65 degrees none; 120 degrees 16 edges at 119.99998843; the half-supported split bottom 8 edges at
180.0; threshold both sides (29.9 flags, 30.1 does not); SR1333 benchmark rollers at roller_edge_deg 0: Kirsch h 7.86 and
Lamé h 10 each 2 edges past 90 by at most 0.8061 degrees, none at the default (no SR1333 flag changes; kirsch.rs still asserts
`!on_support`). The half-supported bar: worst 1.8002 MPa at (3.75, 1.25, 17.5) h 5, 2.9764 MPa ON the edge (5, 0, 18.75) h 2.5,
`on_support` true at both (false at the cut).

OutsideLinear: 100 N none; 10 kN Both (strain 2.800e-2 / 1.175e-3, displacement 19.80 / 1.01 mm); S_y 20 Strain (2.800e-4 /
1.000e-4); E 2 GPa Displacement (19.80 / 1.01 mm); the same with the limit at 50 % none; transversely isotropic 100 kN
Displacement (10.10 / 0.245 mm), yield NaN, no strain test.

## 6. Cost

| study | heap peak at 2d2d5901b | after | Cost.bytes before | after |
|---|---|---|---|---|
| cantilever h 5 envelope | 48,955,952 | 48,955,952 | 69,442,784 | 69,442,784 |
| Lamé h 5 envelope | 11,949,056 | 11,949,056 | 16,942,112 | 16,942,112 |
| Kirsch h 7.86 PCG | 100,046,752 | 100,046,752 | 141,839,456 | 141,839,456 |

(A first build held the roller-edge flags in a separate Vec<bool> through the assembly: +1,681 bytes on the cantilever, exactly
its node count; the flag now sits in the node frame's padding.)

## 7. Identities and tolerances

| claim | measured | pinned |
|---|---|---|
| eta / energy norm of a uniform stress (T10, T4, TI rotated) | 2.03e-14, 7.13e-15, 1.74e-14 | 1e-12 |
| recovered uniform stress | 8.70e-13 MPa | 1e-10 |
| S' D' = I (iso, TI, rotated) | 1.1e-16 .. 6.7e-16 | 1e-12 |
| energy identity (cantilever h 10) | 1.48e-11 | 1e-10 |
| Lamé theta | 0.9807 .. 1.0321 | +/- 1e-3 per level |
| Richardson manufactured | 6.7e-14 | 1e-12 |

## Go-red by mutation

`gored/*.txt`: 12 mutations (balance scale; compliance Reuter scaling; SPR degree 1; eta on TET4; eta from the average; the
recovered field replaced by the average; sagitta factor 2; roller convexity flipped; displacement test skipped; Richardson
without the −1; the estimate's bytes inflated; a `std::` path for the no_std check), each rc 101 and restored byte-identical
by sha256. The three on estimate.rs were re-run after the conditioning certificate.
