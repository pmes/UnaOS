# VUGFEASTATIC (SR1333): measured results

MEASURE: PASS (the seat's line and its nine conditions are in design.md and the commit body). Cut c4b912f58, branch
exec-rmbp-vugfeastatic. Source of every number: `after-cargo-test.txt`, the run `cargo test --offline --locked
--no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p volmesh_core -p material_core -p fea_core --
--nocapture --test-threads=1`: rc 0, 63 binaries, 228 passed / 0 failed / 0 ignored (baseline at the cut: 55 binaries,
209 / 0 / 0; every baseline name present after, 19 names added, all fea_core's).

Machine: 4-core Xeon @ 2.10 GHz shared with other executors, rustc 1.101.0-nightly, the DEV profile (unoptimized, as
`cargo test` builds it), one test thread. Wall time of the seven-crate run: 3 m 47 s (real); of `cargo test -p fea_core`
alone: 3 m 45 s (real; the same tests, measured before the Kirsch pin was written); the study binaries: cantilever_study 63.5 s,
kirsch 78.7 s, gravity 30.7 s, lame 19.7 s, balance 2.9 s, refuse 1.7 s, transverse 1.2 s, rigid 0.5 s. No `#[ignore]`.

Units mm-N-s-t (MPa). "Target" is the plan's (§3.3) or the brief's; "pinned" is the measured value with its margin.
A row is MET or MISS; no target was widened.

## The cost of a study (what the face arcs and the bench read)

| benchmark, h | nodes | T10 | DOF | held DOF | peak bytes | road | PCG it | true residual | balance force / moment | ms |
|---|---|---|---|---|---|---|---|---|---|---|
| cantilever 10 | 273 | 120 | 819 | 39 | 8.7 MB | envelope | 0 | 5.74e-11 | 4.3e-11 / 6.0e-12 | 90 |
| cantilever 10 | 273 | 120 | 819 | 39 | 8.7 MB | PCG | 526 | 7.91e-10 | 7.2e-10 / 6.6e-11 | 341 |
| cantilever 5 | 1681 | 960 | 5043 | 123 | 69.4 MB | envelope | 0 | 3.07e-10 | 2.8e-11 / 2.9e-12 | 2447 |
| cantilever 5 | 1681 | 960 | 5043 | 123 | 69.4 MB | PCG | 1055 | 7.35e-10 | 3.5e-10 / 5.4e-11 | 5224 |
| cantilever 3.333 | 5856 | 3330 | 17568 | 288 | 240.9 MB | envelope | 0 | 7.93e-10 | 1.9e-10 / 4.2e-11 | 28521 |
| cantilever 3.333 | 5856 | 3330 | 17568 | 288 | 240.9 MB | PCG | 1747 | 8.07e-10 | 3.0e-10 / 9.7e-11 | 25792 |
| gravity cantilever 3.333 | 5856 | 3330 | 17568 | 288 | 240.9 MB | envelope | 0 | 1.97e-9 | 1.9e-11 / 1.0e-11 | 24909 |
| hanging bar 5 | 1681 | 960 | 5043 | 44 | 69.4 MB | envelope | 0 | 2.02e-12 | 6.8e-14 / 6.7e-15 | 2347 |
| Kirsch 7.86 | 4122 | 1959 | 12366 | 1548 | 141.8 MB | envelope | 0 | 1.46e-12 | 3.5e-13 / 6.0e-14 | 16802 |
| Kirsch 7.86 | 4122 | 1959 | 12366 | 1548 | 141.8 MB | PCG | 785 | 9.59e-10 | 8.8e-11 / 1.3e-11 | 6219 |
| Kirsch 5.24 | 9147 | 4428 | 27441 | 3325 | 320.6 MB | PCG | 963 | 9.97e-10 | 9.9e-11 / 2.4e-11 | 17714 |
| Kirsch 3.93 | 16389 | 7992 | 49167 | 5853 | 578.6 MB | PCG | 1184 | 9.80e-10 | 5.4e-11 / 2.1e-11 | 37244 |
| Lamé 5 | 490 | 234 | 1470 | 188 | 16.9 MB | envelope | 0 | 5.88e-14 | 9.6e-15 / 2.2e-15 | 434 |
| Lamé 5 | 490 | 234 | 1470 | 188 | 16.9 MB | PCG | 205 | 8.61e-10 | 1.1e-10 / 4.8e-11 | 323 |
| Lamé 2.5 | 3267 | 1944 | 9801 | 579 | 140.6 MB | envelope | 0 | 3.25e-13 | 2.9e-14 / 2.4e-15 | 17564 |
| transverse 5 | 369 | 192 | 1107 | 44 | 13.9 MB | envelope | 0 | 5.88e-14 | 9.5e-15 / 9.9e-16 | 408 |

The peak bytes at every size above are the ASSEMBLY's (SR1330 `assemble`: the full element triplets, about 72 KB per T10
element), larger than the envelope factor's; so a budget that admits a study's assembly admits its envelope, and Auto's
envelope-to-PCG branch is not reachable through a study at the suite's sizes (the crossover is near 60-100k-DOF
cube-like bodies; a T4 plate at h 1.965 measured 742.4 MB assembly against 274.3 MB of envelope values). The branch is
`solve::choose_road`, a pure fn unit-tested on both outcomes and the boundary (`solve::tests::
auto_takes_the_envelope_when_it_fits_and_pcg_when_it_does_not`, its ONLY cover; a renumbered mesh cannot force it, since
RCM runs inside the envelope road and inside the estimate). Kirsch's 5.24 and 3.93 levels run `Road::Pcg` explicitly (the
3.93 envelope is 227 MB / 394 s, measured in design.md), so it stays out of the suite. Owed: FEA-ASSEMBLY-STREAM.

PCG (3x3 block-Jacobi) is run at the caller's stop 1e-9 (`PCG_REL_TOL`) and 4 x DOF iterations: block-Jacobi stalls near
1e-9 to 1e-10 on bending (design.md: stop 1e-12 did not converge on the 819-DOF cantilever), and the envelope's own true
residual reaches 1.97e-9 on the 17,568-DOF gravity cantilever (the rounding floor eps x cond). `Cost::residual` is the
TRUE |K_ff u − f| / |f| recomputed with `SymCsr::mul` after either road.

## (a) Cantilever, end load, T10 (`cantilever_study.rs`)

L 100, 10 x 10, E 200 GPa, nu 0.3, P 100 N; Euler-Bernoulli 0.20000 mm; Timoshenko (k 5/6) 0.20156 mm; Cowper (k 0.8497)
0.20153 mm; sigma_zz at z = 50, y = 10: 30 MPa.

| h | tip (mm) | tip / Timoshenko − 1 | target | mid-span sigma_zz / 30 − 1 | target | root-face peak vM (MPa) | worst point, vM (MPa) | on_support |
|---|---|---|---|---|---|---|---|---|
| 10 | 0.19740 | −2.0625 % | — | +2.4591 % | — | 47.46 | (0, 10, 10) 56.01 | true |
| 5 | 0.19938 | −1.0813 % | — | +0.2248 % | — | 49.12 | (0, 0, 5) 60.90 | true |
| 3.333 | 0.19978 | −0.8821 % | 1 %: MET | +0.1132 % | 2 %: MET | 56.72 | (10, 0, 3.33) 61.88 | true |

Pinned: the ratios to +/- 5e-5. Converges from BELOW Timoshenko (the fully held root face cannot contract laterally).
The root singularity: the root-face peak rises with refinement (47.5, 49.1, 56.7 MPa) and the averaged worst point sits
ONE element layer off the held face (z = h), inside the elements touching it, at every level; `on_support` reaches that
layer (the seat's approved widening of MEASURE condition 4). Roads agree to 1.49e-11, 7.11e-12, 1.70e-10 (pinned 5e-10).
Determinism: the h 10 study run twice, displacement and nodal stress bits equal.

## (f) The T4 counter-example on the same meshes (corner tetrahedra)

| h | T4 tip / Timoshenko − 1 | T4 mid-span sigma_zz / 30 − 1 | T10 tip / Timoshenko − 1 |
|---|---|---|---|
| 10 | −72.5605 % | −84.5175 % | −2.0625 % |
| 5 | −44.0411 % | −53.4943 % | −1.0813 % |
| 3.333 | −26.1934 % | −34.4580 % | −0.8821 % |

T4 worse than T10 at every level (asserted); ratios pinned +/- 5e-5. (Plan target: "the test prints the T4 error and
asserts it is worse than T10": MET.)

## (b) Cantilever under its own weight, steel-s235 (`gravity.rs`)

w = rho g A = 7.70085e-3 N/mm; Euler-Bernoulli w L⁴ / (8 E I) = 5.5006e-4 mm; Timoshenko adds w L² / (2 k G A).

| h | tip / Timoshenko − 1 | target | reaction / weight − 1 | target |
|---|---|---|---|---|
| 10 | −2.6619 % | — | +7.2e-12 | — |
| 5 | −1.4173 % | — | −1.5e-12 | — |
| 3.333 | −1.1596 % | 1 % (as (a)): MISS by 0.16 % | −1.9e-11 | 1e-9: MET |

No plan target exists for (b); against (a)'s 1 % the finest level MISSES (the same fully held root effect, converging
from below beam theory). Pinned: tip ratios +/- 5e-5, reaction 1e-10. Roads 1.50e-11. Determinism: bits equal. Every
result says `recalled` (steel-s235's figures are recalled in material_core).

## (e) Bar hanging under its own weight, steel-s235 (`gravity.rs`)

| h | elongation / (rho g L² / 2E) − 1 | mid-height sigma_zz / (rho g 50) − 1 | reaction / weight − 1 |
|---|---|---|---|
| 10 | +2.2e-16 | +4.5e-8 | −3.0e-15 |
| 5 | +7.4e-14 | +3.3e-12 | +6.1e-14 |

Targets: stress 1 % (MET), reaction 1e-9 (MET). Pinned: elongation 1e-12, sigma_zz 1e-6, reaction 1e-10. The stated
0.15 % bound of the roller-held top did not appear in the area-weighted mean elongation. Roads 3.67e-10.

## (c) Plate with a hole, quarter model (`kirsch.rs`)

Kirsch 3; Heywood gross Kt = (2 + (1 − d/W)³) / (1 − d/W) = 3.0322 at d/W = 0.1.

| h | element edges per quarter circle | Kt | Kt / 3 − 1 | Kt / Heywood − 1 | target | worst point | on_support |
|---|---|---|---|---|---|---|---|
| 7.86 | 2 | 2.6269 | −12.438 % | −13.368 % | — | (0, 10, 0) | false |
| 5.24 | 3 | 2.8351 | −5.495 % | −6.499 % | — | (0, 10, 1) | false |
| 3.93 | 4 | 2.9239 | −2.535 % | −3.571 % | 3 % with 16 per quarter circle: **MISS** (4 per quarter circle) | (0, 10, 0) | false |

MISS: −3.57 % at the finest level the uniform-h mesher reaches in the suite; the fix is a graded mesh (owed
VOLMESH-GRADED). The hole-face nodes, corners AND mid-edge nodes, lie on the true circle: the largest |r − 10| measured
0.0 at every level (volmesh_core places the mid-edge nodes by the sweep map at the arc's parametric midpoint). The peak is
at the hole edge (0, 10) on the axis normal to the load, `on_support` false (no Fixed / Point support; the symmetry rollers
make no singularity). Pinned Kt +/- 1e-4. Roads 7.06e-11 (h 7.86).

## (d) Thick-walled cylinder, open ends (`lame.rs`)

Lamé: sigma_theta 166.667 / 66.667 MPa at r_i / r_o; sigma_r −100 / 0; u_r 9.8333e-3 / 6.6667e-3 mm.

| h | hoop r_i | target | hoop r_o | sigma_r r_i (MPa) | sigma_r r_o (MPa) | u_r r_i | u_r r_o | target |
|---|---|---|---|---|---|---|---|---|
| 5 | −1.0912 % | 1 %: MISS | −0.3705 % | −98.913 | 0.325 | −0.0804 % | −0.0540 % | 1 %: MET |
| 2.5 | −0.4374 % | 1 %: MET | −0.0528 % | −99.299 | 0.051 | −0.0065 % | −0.0040 % | 1 %: MET |

Pinned +/- 5e-5. Roads 2.59e-10 (h 5). Determinism: bits equal. The oblique-roller check: the h 5 study rotated rigidly
by R (rotation 0.7 rad about (0.3, −0.5, 0.8)): max |R u − u_rot| / max |u| = 7.91e-14, von Mises 5.89e-14 of the peak
(pinned 1e-12).

## (g) Transversely isotropic bar (`transverse.rs`)

delta_along = 1.000000000000e-2 mm (F L / (A E_z) = 1e-2), delta_across = 6.666666666667e-3 mm (F L / (A E_xy)), ratio
1.499999999999972 against E_xy / E_z = 1.5: 1.8e-14 relative (target 1e-10: MET; pinned 1e-10). Roads 7.15e-11.

## The rigid-mode, refusal and balance tables

| test | measured |
|---|---|
| roller on one face (`rigid.rs`) | `[SlidePlane { normal: z }, Rotate { axis: z, through: (5, 5, ...) }]`; Display "Unconstrained: the supports leave 3 rigid motion(s) free: free to slide in the plane normal to z; free to rotate about the axis along z through (5.000, 5.000, ...)" |
| fixed face / three rollers / one point / none | held / held / RotateAny through (0, 0, 0) / TranslateAny + RotateAny through (5, 5, 50) |
| Fixed chamfer face 0.99 x 1 mm on a 100 x 10 x 1 body | held (MEASURE condition 9) |
| two disconnected T10 islands, one Fixed | `Disconnected { pieces: 2 }` from `run` and `free_modes` (MEASURE condition 1) |
| refusals | NoSuchFace (support, load), LoadOnSupport, NoSuchNode, NoLoad (none; zero force), RollerNotPlanar (the annulus cylinder: 7.857 mm off the plane), Material(MaterialField poisson) from steel-a36, TooLarge { 120 elements, 819 DOF, 2,592,000 bytes, budget 100,000 }, Solve(NotConverged { 3276, 5.5e-11 }) for a PCG stop of 1e-15 |
| OutsideLinear (a flag, not a refusal) | P 10 kN on the cantilever: peak 5600.5 MPa past yield 235, factor of safety 0.042, displacements returned; P 100 N: no flag |
| loose PCG stop 1e-3 | Unbalanced: force 7.77e-5, moment 1.48e-5 relative, past 1e-9 (MEASURE condition 3: refused without gating on the residual) |
| Clapeyron | strain energy 9.969024402773 N mm, half the work 9.969024402612: 1.6e-11 (pinned 1e-10) |
| roller reaction | (0.0, 0.0, −100.00000000000016) N: purely normal (MEASURE condition 2) |
| printed part, ultimate only | MaxPrincipal, factor 49.99999999999739 (closed form 50), note "printed: no interlayer data, factor of safety is an upper bound", recalled true |

## Tolerances met (measured, then pinned)

| claim | reference | measured worst | pinned |
|---|---|---|---|
| balance, every benchmark | plan 1e-9 | 7.2e-10 (PCG, cantilever h 10) | the core's `BALANCE_REL` 1e-9 |
| roads agree | envelope vs PCG at stop 1e-9 | 3.67e-10 (hanging bar h 10) | 5e-10 (cantilever) / 1e-9 |
| reactions = weight | rho g V | 1.9e-11 | 1e-10 |
| uniform stress (transverse) | F L / (A E) | 1.8e-14 | 1e-10 |
| hanging bar elongation | rho g L² / (2E) | 7.4e-14 | 1e-12 |
| rotated study | R u | 7.9e-14 | 1e-12 |
| Clapeyron | ½ fᵀ u | 1.6e-11 | 1e-10 |
| T10 tip (a) | Timoshenko | −0.882 % | ratio +/- 5e-5 (target 1 %: MET) |
| Kirsch Kt (c) | Heywood 3.032 | −3.571 % | +/- 1e-4 (target 3 %: MISS) |
| Lamé hoop r_i (d) | 166.67 MPa | −0.437 % | +/- 5e-5 (target 1 %: MET) |

## MISS rows (listed in the hand-back and the ledger row)

1. Kirsch Kt at 4 element edges per quarter circle: −3.571 % vs the 3 % target (target set for 16 per quarter circle).
   Fix: VOLMESH-GRADED.
2. Gravity cantilever tip at h 3.333: −1.160 % vs (a)'s 1 % (no plan target for (b)). Same fully-held-root effect as (a).
3. Lamé hoop at r_i at the coarse level h 5: −1.091 % (MET at h 2.5).

## Go-red by mutation

See gored/*.txt: each mutation, the command, its rc, and the sha256 of the file before and after the restore.
