# VUGVOLMESH (SR1329): measured results

MEASURE: PASS (the seat's line is in the commit body). Cut 99a98dab6, branch exec-rmbp-vugvolmesh.
Source of every number: `after-cargo-test.txt` (the run `cargo test --offline --locked --no-fail-fast -p geom_core
-p sketch_core -p mesh_core -p brep_core -p volmesh_core -- --nocapture --test-threads=1`, rc 0, 31 binaries,
156 passed / 0 failed / 0 ignored).

## Mesh table per fixture and h (MEASURE condition (d): fea_core sizes its benchmark meshes from it)

Machine: 4-core Intel Xeon @ 2.10 GHz shared with other executors, rustc 1.101.0-nightly, the DEV profile
(unoptimized, as `cargo test` builds it), one test thread. Time is `mesh_sweep` wall time (validate, replay,
triangulate, sweep, T10 check, tag, stats). Volume error is |V_T10 - V_exact| / V_exact against brep_core's closed form.

| fixture | h (mm) | nodes | T10 | min 2D angle (deg) | min dihedral (deg) | max dihedral (deg) | volume error | ms |
|---|---|---|---|---|---|---|---|---|
| cantilever bar | 5 | 1681 | 960 | 45.00 | 26.57 | 129.23 | 1.091e-15 | 120.7 |
| cantilever bar | 2.5 | 12393 | 7920 | 28.36 | 20.42 | 143.31 | 4.384e-14 | 635.1 |
| cantilever bar | 1.25 | 92897 | 63840 | 26.57 | 19.99 | 144.74 | 7.458e-14 | 3445.2 |
| hemisphere (revolved) | 7.86 | 133 | 56 | 38.82 | 30.62 | 111.68 | 6.293e-3 | 3.4 |
| hemisphere (revolved) | 3.93 | 1707 | 1024 | 26.57 | 16.59 | 136.19 | 1.514e-4 | 86.4 |
| hemisphere (revolved) | 1.965 | 11661 | 7744 | 28.68 | 7.82 | 136.63 | 8.311e-6 | 347.3 |
| plate with hole (quarter) | 7.86 | 4122 | 1959 | 24.55 | 12.31 | 122.79 | 6.161e-6 | 135.1 |
| plate with hole (quarter) | 3.93 | 16389 | 7992 | 26.61 | 19.61 | 136.91 | 3.904e-7 | 610.5 |
| plate with hole (quarter) | 1.965 | 108320 | 64170 | 25.95 | 19.60 | 138.60 | 2.162e-8 | 4777.8 |
| stepped shaft (revolved) | 7.86 | 979 | 528 | 30.21 | 26.55 | 128.37 | 7.783e-4 | 37.1 |
| stepped shaft (revolved) | 3.93 | 6871 | 4512 | 26.44 | 13.62 | 146.06 | 4.932e-5 | 300.6 |
| stepped shaft (revolved) | 1.965 | 61007 | 43136 | 26.06 | 6.01 | 146.41 | 3.093e-6 | 3496.3 |
| thick cylinder (extruded annulus) | 7.86 | 735 | 366 | 33.93 | 27.52 | 131.48 | 1.975e-4 | 40.2 |
| thick cylinder (extruded annulus) | 3.93 | 3514 | 2016 | 26.90 | 21.84 | 140.80 | 6.537e-6 | 146.0 |
| thick cylinder (extruded annulus) | 1.965 | 26962 | 17496 | 26.27 | 21.38 | 144.15 | 2.898e-7 | 1189.9 |
| thick cylinder (revolved) | 7.86 | 1248 | 672 | 43.83 | 24.92 | 130.90 | 4.932e-5 | 45.1 |
| thick cylinder (revolved) | 3.93 | 8192 | 5088 | 26.57 | 21.42 | 145.72 | 3.093e-6 | 274.4 |
| thick cylinder (revolved) | 1.965 | 57216 | 38784 | 24.50 | 18.42 | 149.63 | 1.935e-7 | 2660.6 |

Observed convergence rates of the volume error (theory 4: one arc piece leaves r^2 phi^5 / 960):

- hemisphere (revolved): h 7.86 -> 3.93: volume error 6.292586422763449e-3 -> 1.5141691938057636e-4, observed rate 5.377
- hemisphere (revolved): h 3.93 -> 1.965: volume error 1.5141691938057636e-4 -> 8.310949825326091e-6, observed rate 4.187
- plate with hole (quarter): h 7.86 -> 3.93: volume error 6.161097342185876e-6 -> 3.9040848248952317e-7, observed rate 3.980
- plate with hole (quarter): h 3.93 -> 1.965: volume error 3.9040848248952317e-7 -> 2.1615525130232133e-8, observed rate 4.175
- stepped shaft (revolved): h 7.86 -> 3.93: volume error 7.78294179789863e-4 -> 4.931794252024008e-5, observed rate 3.980
- stepped shaft (revolved): h 3.93 -> 1.965: volume error 4.931794252024008e-5 -> 3.0930006401049305e-6, observed rate 3.995
- thick cylinder (extruded annulus): h 7.86 -> 3.93: volume error 1.9752621504408432e-4 -> 6.537195655844385e-6, observed rate 4.917
- thick cylinder (extruded annulus): h 3.93 -> 1.965: volume error 6.537195655844385e-6 -> 2.898292304530052e-7, observed rate 4.495
- thick cylinder (revolved): h 7.86 -> 3.93: volume error 4.9317942539914805e-5 -> 3.09300058110346e-6, observed rate 3.995
- thick cylinder (revolved): h 3.93 -> 1.965: volume error 3.09300058110346e-6 -> 1.9347892227072421e-7, observed rate 3.999

## Tolerances met (measured, then pinned in the tests)

| claim | reference | measured worst | pinned |
|---|---|---|---|
| T10 volume, straight body (cantilever bar) | brep_core closed form 10000 mm3 | 7.5e-14 rel | 1e-12 |
| T10 volume, curved bodies (plate quarter, annulus, revolved wall, stepped shaft) | closed form of the quadratic geometry (parabolic segments / parabolic m-gon) | 6.3e-14 rel (stepped shaft) | 1e-12 |
| flat face areas (caps, planar sides, revolve rings and discs) | the same closed forms | 3.6e-15 rel | 1e-12 |
| curved face areas (parabolic cylinders) | parabola arc length (closed form) x height; the 9-point rule's error | 2.9e-6 rel at 45 degree pieces, 5.8e-12 at 11 degrees | 1e-5 |
| 2D linear area | the chord polygon (shoelace) | 6.2e-16 rel | 1e-12 |
| 2D six-node area | the quadratic boundary's closed form | 2.3e-15 rel | 1e-12 |
| boundary nodes and mids on their arcs | the circle | exact formula | 1e-12 r |
| smallest 2D angle | MIN_ANGLE_DEG 20 | 20.01 deg (crowded profile at h 0.5), 24.5 deg on the fixtures | >= 20 |
| smallest dihedral | measured floor | 6.01 deg (stepped shaft, h 1.965) | > 5 |
| volume convergence rate | theory 4 | 3.98 | >= 3.5 |
| hemisphere (no quadratic closed form) | 2/3 pi r^3 | 8.3e-6 rel at h 1.965, rate 4.19 | rate >= 3.5 |
| kite with a vertex on the axis | brep_core closed form | 1.3e-6 rel at h 2 | 1e-5 |
| quadrature rules | Dirichlet integral of every monomial | 6.2e-16 (tet, degree <= 3), 4.2e-16 (tri, degree <= 4) | 1e-13 |
| hand-built T10 (C3D10 order) | int det Df over the reference tetrahedron | < 1e-15 abs | 1e-15 |
| refused-mesh allocation (MEASURE (c)) | budget x 40 bytes ([u32; 10] per element) | 512 bytes (estimate refusal, budget 1e6); 82,852 of 168,960 bytes, 19.6 bytes per budgeted element (refinement refusal) | < budget x 40 |

## Departures from design.md, each reported in the hand-back

1. The 27-point conical product rule is exact to total degree 3, not 5 as design.md stated (a degree-p monomial
   becomes degree p + 2 in the collapsed direction, and 3-point Gauss-Legendre is exact to 5). Degree 3 is the
   degree of a T10's Jacobian determinant, so every element volume is still exact; the rule doc and the test say
   degree 3 and the test shows degree 4 is NOT exact. The 9-point triangle rule is exact to degree 4.
2. A fifth test binary, `tests/budget.rs`, carries the counting allocator MEASURE condition (c) asked for (a global
   allocator is per binary).
3. `mesh_body` compares each body face's name AND surface with the replay (design.md said names): a body made by a
   different sweep of the same kind (a longer bar) has the same names and is refused NotSwept by its end cap.
4. MeshTooCoarse's `max_h` is an h that passes (r phi over the fewest 45 degree pieces), not "the largest".
5. `Sweep::point(q, s, tol)` is public (MEASURE condition (a): the map is held to brep_core's vertices by a test).
6. The plane table's first go-red mutation (dropping the angle criterion) did not fire (the size criterion alone kept
   the fixtures above 20 degrees); it is kept as `gored-plane-weak-mutation.txt` and replaced by the curve-midpoint
   mutation (`gored-plane.txt`, rc 101).
