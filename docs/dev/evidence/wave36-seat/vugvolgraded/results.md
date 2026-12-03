# VUGVOLGRADED (SR1336): measured results

MEASURE: PASS (the seat's line, rulings R1 / R2 and conditions 1-5 are in the commit body). Cut 2d2d5901b, branch
exec-rmbp-vugvolgraded. Host cargo only, the DEV profile, 4-core shared machine, rustc 1.101.0-nightly.

## Suites

| run | binaries | passed | failed | ignored | wall | log |
|---|---|---|---|---|---|---|
| seven cad crates at the cut (`cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p volmesh_core -p material_core -p fea_core -- --nocapture --test-threads=1`) | 63 | 228 | 0 | 0 | — | baseline-cargo-test.txt |
| the same command after | 68 | 244 | 0 | 0 | 336 s | after-cargo-test.txt |
| `cargo test -p volmesh_core` after | — | 37 | 0 | 0 | 64 s | suite-volmesh_core.txt |
| `cargo test -p fea_core` after (MEASURE condition 5: under 8 min) | — | 43 | 0 | 0 | 322 s | suite-fea_core.txt |
| `fea_core --test kirsch_graded` alone | 1 | 2 | 0 | 0 | 48.6 s | (kirsch_graded's WALL lines in after-cargo-test.txt) |
| `cargo check -p volmesh_core --no-default-features` | — | — | — | — | rc 0 | nostd-check.txt (go-red gored/nostd.txt rc 101) |

Name sets: every baseline name present after; 16 added, all this arc's (uniform_identity 1, graded 4, graded_refuse 7,
jacobian 1, the size.rs unit test 1, kirsch_graded 2).

## Uniform byte identity (R1, tests/uniform_identity.rs)

28 meshes (every SR1329 fixture and every mesh fea_core's benchmarks build) measured on the UNTOUCHED source at the cut
(identity-baseline.txt: `git status` shows only the new test file) and pinned: node, tet and boundary counts and an
FNV-1a 64 digest of node bits, tets and boundary. After the change: all 28 equal, and `mesh_sweep_sized` with
`SizeField::new()` equal bit for bit, `size_at` = h. ONE road: `mesh_sweep` / `mesh_body` are thin calls of
`mesh_sweep_sized` / `mesh_body_sized` with `SizeField::new()`; each stage has one implementation with a uniform arm
(`cdt::Size::Uniform`, `profile::uniform_params`, `Map::layers`).

## The proof: the plate with a hole (fea_core/tests/kirsch_graded.rs)

Heywood gross Kt 3.0322 at d / W 0.1; far field 10 (the largest the Aspect bound admitted at 16 per quarter circle,
of 10 / 12.5 / 15 / 20 / 25 / 30 / 40: 20; at 25 element 142 at (87.5, 96.9, 1.0) refused with 4.52 degrees).

| per_quarter_turn | element edges on the quarter circle | nodes | T10 | DOF | bytes | road | PCG it | residual | balance force / moment | ms | Kt | vs Heywood | vs Kirsch 3 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 4 | 5 | 2,787 | 1,302 | 8,361 | 94.3 MB | PCG | 748 | 9.86e-10 | 9.4e-11 / 2.5e-11 | 4,324 | 2.9143 | -3.888 % | -2.856 % |
| 8 | 9 | 3,399 | 1,590 | 10,197 | 115.1 MB | PCG | 787 | 9.83e-10 | 7.1e-11 / 7.2e-12 | 4,745 | 3.0811 | +1.613 % | +2.705 % |
| 16 | 18 | 4,140 | 1,941 | 12,420 | 140.5 MB | PCG | 806 | 9.87e-10 | 7.2e-11 / 1.9e-11 | 6,179 | 3.0846 | +1.728 % | +2.821 % |

TARGET 3 % of Heywood with 16 per quarter circle: **MET (+1.728 %)**. Edges on the circle exceed n by Ruppert's
encroachment splits (the largest piece is a quarter turn / n). Roads at n 4: envelope vs PCG 5.69e-11 (pinned 1e-9).
The hole-face nodes, corners and mid-edge, at |r - 10| = 0.0 (n 4, 8) and 1.78e-15 mm (n 16). The peak on the hole at
every level, at (0, 10) from n 8 (n 4: (1.951, 9.808), one node off the axis).

Against SR1333's uniform rows (its results.md): uniform h 3.93, 4 per quarter circle: -3.571 % at 49,167 DOF,
578.6 MB, 37,244 ms (PCG; the envelope 227 MB / 394 s). Graded n 4 (comparable error, -3.888 %): DOF ratio 0.170,
bytes ratio 0.163. Graded n 16 (+1.728 %, inside the target the uniform mesh never reached): DOF ratio 0.253, bytes
ratio 0.243, time 9.2 s vs 37.2 s.

Where the remaining error lives (measured once, kirsch-graded-first.txt, then kept out of the suite for its 71 s): n 16
under far field 5: Kt 3.0814 (+1.621 %, 33,498 DOF); n 32 under far field 10: 3.0867 (+1.798 %, 29,490 DOF). Kt has
converged near 3.08 to 3.09: the +1.6 to 1.8 % against Heywood is the model (a finite 200 mm plate, 3D; kirsch.rs names
the finite length), not the mesh.

## Lamé graded toward the bore (kirsch_graded.rs)

per_quarter_turn 8, the bore face (its Name read off the mesh) sized a quarter turn / 16 = 0.98 mm, far field 5.

| mesh | hoop r_i | hoop r_o | u_r r_i | u_r r_o | DOF | bytes | ms |
|---|---|---|---|---|---|---|---|
| graded | -0.0738 % | -0.1292 % | -0.0016 % | -0.0008 % | 12,609 | 182.2 MB | 5,310 (PCG) |
| uniform h 2.5 (lame.rs, SR1333) | -0.4374 % | -0.0528 % | -0.0065 % | -0.0040 % | 9,801 | 140.6 MB | 17,564 (envelope) |

Target 1 % at r_i: MET. The graded mesh is 1.29 x the uniform DOF for 5.9 x less hoop error at the bore (its 4 layers
along the 10 mm bore are set by ASPECT_LAYER against the 0.98 bore size). Pinned +/- 5e-5.

## Graded volmesh fixtures (tests/graded.rs), per_quarter_turn 2 / 4 / 8 / 16

| fixture (far field) | T10 at n 16 | layers at n 16 | volume vs quadratic closed form (worst) | volume error vs exact, n 2 / 4 / 8 / 16 | rate asserted (curvature count binding) |
|---|---|---|---|---|---|
| quarter plate x 2 (10) | 1,941 | 1 | 2.4e-15 | 6.16e-6 / 2.99e-7 / 2.16e-8 / 1.35e-9 | 4.365, 3.790, 3.999 |
| annulus x 10 (8) | 11,520 | 4 | 7.9e-15 | 1.94e-4 / 5.82e-6 / 3.46e-6 / 1.93e-7 | 4.166 (n 8 -> 16) |
| quarter annulus x 10, bore face sized (5) | 10,353 | 7 | 2.3e-14 | 1.70e-6 / 3.54e-6 / 1.18e-6 / 1.94e-7 | printed only (two sources) |
| wall revolved (8) | 2,688 | 64 | 1.1e-14 | 4.93e-5 / 4.93e-5 / 3.09e-6 / 1.93e-7 | 3.995, 3.999 |

The order of the geometric error: a quadratic (parabolic) edge piece of angle phi leaves r^2 phi^5 / 960 of section,
so a quarter arc of n pieces leaves O(n^-4): observed 3.79 to 4.37 where each curved entity carries exactly its
curvature count, pinned >= 3.5. Where the far field or a nearby source gives an entity more pieces, the error does not
follow n (the volume still equals the closed form); the rate is then printed only.

## Tolerances and bands met (measured, then pinned)

| claim | reference | measured | pinned |
|---|---|---|---|
| uniform meshes | SR1329 / SR1333 bits at the cut | 28 / 28 digests equal | equality |
| graded volume | quadratic closed form | 2.3e-14 worst | 1e-12 |
| flat face areas / curved face areas | exact / L x parabolic arc length | (inside) | 1e-12 / 1e-5 |
| boundary nodes on their surfaces | brep `Surface::distance` | (inside) | 1e-9 |
| hole nodes on the circle | r = 10 | 1.78e-15 mm | 1e-12 |
| 2D smallest angle | MIN_ANGLE_DEG 20 | 22.86 deg | >= 20 |
| size conformance, edge / h(midpoint) | Ruppert: <= 2 / sqrt 3 = 1.1547 at the centroid | 0.4336 .. 1.1540 | 0.40 .. 1.16 |
| field gradation, h(q) / h(p) one size apart | grade 1.3 | 1.2991 | <= 1.3 (and Lipschitz on every edge) |
| boundary consecutive piece ratio | — (Ruppert halves a piece next to an unsplit one) | 2.6842 | <= 2.75 |
| interior adjacent-triangle mean-edge ratio | uniform h 3.93 plate: 1.621 | 1.7822 | <= 1.85 |
| dihedral band, graded | [5, 175] (SR1329's) | 7.047 .. 154.749 | 7.0 .. 155.5 |
| estimate / real T10 (condition 4) | upper bound | 1.262 .. 1.786 | >= 1 |
| det J / 6V at corners, TET4, TET11 (jacobian.rs) | > 0 | 0.4229 (uniform shaft h 3.93) .. 1 | > 0 |
| COUNT_ROUNDING | integral = N to rounding | worst |I - N| / N 3.5e-15; 1 of 192 above N | count = N |
| Kt (kirsch_graded) | Heywood 3.0322 | +1.728 % at n 16 | +/- 1e-4; 3 % MET |
| Lamé hoop r_i | 166.67 MPa | -0.0738 % | +/- 5e-5; 1 % MET |

## Refusals (tests/graded_refuse.rs), with the Display a face shows

| input | refusal |
|---|---|
| per_quarter_turn 0, 1 | `BadParam("per_quarter_turn")` |
| grade 1.0, 0.7, NaN, inf (also on a field with no source) | `BadParam("grade")` |
| face size on [Extrude Side 0 99]; CapEnd of a full revolve; a Revolve name on an extrude | `NoSuchFace { name }` ("NoSuchFace: the body carries no side or cap face named [Extrude Side 0 99]") |
| face size 5e-7, far field 1e-7, per_quarter_turn 2e7 on r 10 | `SizeBelowTol { size }` |
| NaN face size | `BadParam("face size")` |
| per_quarter_turn 4096, budget 1e5 | `TooLarge { elements: 2,828,199,654, budget: 100,000 }`, peak 1,676,924 bytes < 4,000,000 |
| 10 x 10 x 0.2 under field 30 | `Aspect` ("element 0 at (7.500, 5.000, 0.050) has a 1.15 degree dihedral angle ...; use a finer far field ... or more layers ..."); field 1 meshes |
| stepped shaft revolved at 16 per quarter turn, far field 8 and 2 | `Aspect` at r 6.24 (4.66 deg) and r 1.87 (3.83 deg): the tangential edge rho alpha / m shrinks toward the axis whatever the in-plane size; 8 per quarter turn meshes. Owed VOLMESH-AXIS-GRADE |
| a revolve sized by a face only (no curvature rule) at h 20 | `MeshTooCoarse { entity: Sweep }` (the uniform layer rule kept) |

## Go-red (gored/*.txt: command, rc, sha256 before and after the restore, all byte-identical)

| table | mutation | rc |
|---|---|---|
| uniform_identity | the uniform node parameter reassociated `t0 + (t1 - t0) * (i / k)` | 101 (fea lame h 2.5 digest moved) |
| (first try, recorded) | the size divisor 3.0 -> 3.0000001 | 0: no mesh moved; too weak, replaced |
| size.rs COUNT_ROUNDING (R2) | COUNT_ROUNDING = 0.0 | 101 (length 10, N 61: 62 pieces) |
| graded | the field ignored in Ruppert's size test (`f.h_far`) | 101 (conformance) |
| graded_refuse | NoSuchFace replaced by BadParam | 101 |
| jacobian | a boundary mid node moved off its curve (x 1.3) | 101 (ElementInverted) |
| kirsch_graded | the curvature sources not applied | 101 (Kt 2.9658 at n 16 vs pinned 3.0846) |
| no_std | `use std::vec::Vec` in lib.rs | 101 |

## Second commit: the default thread count (the seat's verification of 82b34e88d)

The seat found `a_field_past_the_budget_refuses_too_large_before_allocating` failing under the DEFAULT thread count
(it passed alone and under `--test-threads=1`, which every run above used): its counting global allocator is
process-wide, so graded_refuse.rs's other tests, allocating on other threads, raised the measured peak. Fix: the test
moved to its own binary, tests/graded_budget.rs, holding exactly one `#[test]`; graded_refuse.rs has no allocator now.
Swept for the same fault: no other test of this arc counts allocations; every wall-clock use (graded.rs,
kirsch_graded.rs) prints and asserts nothing; SR1329's tests/budget.rs counts allocations but is alone in its binary.

| run (default thread count, logs in default-threads/) | rc | result |
|---|---|---|
| `cargo test -p volmesh_core` x 3 | 0, 0, 0 | 12 binaries, 37 passed / 0 failed each |
| `cargo test -p fea_core --test kirsch_graded` x 3 | 0, 0, 0 | 2 passed / 0 failed each |
| the seven-crate run without `--test-threads=1` | EXIT 0 | 69 binaries, 244 passed / 0 failed / 0 ignored, 335 s, the same names |
| at the cut 2d2d5901b (throwaway worktree): `cargo test -p volmesh_core -p fea_core` | EXIT 0 | 30 binaries, 64 passed / 0 failed: SR1329's and SR1333's tests carry no single-thread dependence |
