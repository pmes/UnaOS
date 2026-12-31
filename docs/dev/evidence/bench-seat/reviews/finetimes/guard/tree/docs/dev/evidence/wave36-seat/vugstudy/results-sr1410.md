# SR1410 FEAROUNDHOLE: the round hole through the document; the coarser mesh checked against the finer; the peak estimate worded for what it is

Branch exec-rmbp-vugstudy, commit 4 of 4. doc_core tests/study_round.rs (ONE test, its own binary) and
tests/study_round_fine.rs (condition 1) new. fea_core and README wording changes (condition 1's ruling).

## The proof (tests/study_round.rs, dev profile)

The SR1371 cantilever with a ROUND hole r 2 along y at x 5, z 50; h 5, quarter 4; every word as written.

| figure | value | asserted |
|---|---|---|
| tets | 11,823 | at most 15,000 |
| DOF | 53,580 | |
| road | PCG IC(0), 303 iterations, no shift | not the envelope (the watch stops any factor) |
| energy | 9.738658 N mm, +2.947 % over the plain bar on the same road | above the plain bar's |
| peak von Mises within 5 mm of the hole | 87.688 MPa | at least the net-section 50 MPa |
| dev wall time, plain bar and round hole together | 45.8 s at load 5.48 4.76 4.90 | under the 120 s guard |

The plate-bending bracket, (5 + 3ν) / (3 + ν) = 1.79 (Goodier 1936) toward 3 on the net nominal, is RECALLED, DOES NOT
MATCH, NOT USED: both meshes read below its lower end, 87.7 and 86.4 against 89.5. Release (the design's probe of the
same code): mesh 0.70 s + PCG 5.9 s, about 7 s, under the 10 s target.

## Condition 1 under the ruling (option (c)): estimate-coverage.md

Energy is asserted on both parts and covered by a factor of about five and eleven. The peak difference is printed and
recorded, not asserted: the lug's 1.09 % is past its 0.94 % peak_gap. FEA-PEAK-ESTIMATE is the next arc (SR1421 onward).

## The peak estimate worded for what it is (the ruling's list)

Changed (doc comments and a README cell; no Display or printed sentence carried the peak estimate, so no sentence pin
moves):

| site | old | new |
|---|---|---|
| fea_core/src/lib.rs module doc, the `estimate` bullet | "every result carries how wrong it may be" | "every result carries an ESTIMATE of its error (an estimate, not a bound; ... the recovered and reported peaks' gap is a consistency measure, not a bound on the peak's mesh dependence)" |
| fea_core/src/estimate.rs:4 | "A study that knows how wrong it may be" | "A study that ESTIMATES how wrong it may be ... An estimate, not a bound (... on the SR1349 lug it read 0.94 % where two meshes' peaks differ by 1.09 %; ... FEA-PEAK-ESTIMATE)" |
| fea_core/src/result.rs, `ErrorEstimate`'s doc | "How wrong the study may be" | "The study's error ESTIMATE: the energy-norm estimate of how wrong the displacement field may be, and the recovered field beside the reported one with the gap between their peaks (how far the two peaks agree; not a bound on the peak's mesh dependence). An estimate, not a bound." |
| unaos/libs/cad/README.md, the fea_core row | "every result carries how wrong it may be" | "every result carries an ESTIMATE of its error, not a bound", and the peak gap "(how far the recovered and reported peaks agree, not a bound on the peak's mesh dependence)" |

Already saying only what it is, unchanged:
- fea_core/src/result.rs:133 (`peak_gap`: "(recovered peak − reported peak) / reported peak").
- result.rs:18 and estimate.rs:24 ("the gap between the two peaks").
- vug.md's VUGFEAESTIMATE clause ("carries its own error estimate", the energy norm; no peak claim).
- doc_core, vugface_core and vug-view print or show no peak estimate.
- The SR1335 ledger row is a historical record, left as written; this row records the correction.

## Condition 6: three holes, over target (FEA-SCALE owed)

The bar with three round holes at z 50, 65, 80, h 5, quarter 4. Release, the design's probes of this road (octree and
grade 1.6), round/batchB-log.txt and batchC-log.txt:

| stage | measured |
|---|---|
| mesh | 3.2 s, 29,078 tetrahedra, 129,513 DOF |
| IC(0) | breaks down unshifted (pivot −1.4e5); holds at shift 0.1 |
| PCG | 868 iterations, 32.5 s (block-Jacobi 59.8 s; the envelope would be 3.0e13 multiply-adds before SR1408's mesh) |
| total | about 36 s, over the 10 s target |

The time is in the iterations. A shift of 0.1 weakens the preconditioner: 868 iterations where one hole took 518 on
41 % of the DOF.

What would bring it down, owed as FEA-SCALE:
- a stronger preconditioner (multigrid, algebraic or geometric on the mesh's own hierarchy);
- IC with fill, so it does not need a large shift;
- VOLMESH-TIE, so the mesher's restarts do not refine regions the field does not ask for.

## Go-reds (study_round; applied, run, reverted)

| change | what fails |
|---|---|
| the cost rule off | the study reaches a factor and the watch stops it (18 s) |
| the study grade back to 1.3 | 20,851 tets, past 15,000 |
| the old octree rule | 18,952 tets, past 15,000 |

## The ONE final run (R143), dev profile, through the load wrapper (load 3.57 at start)

`cargo test -p geom_core -p volmesh_core -p fea_core -p doc_core --no-fail-fast`: 104 binaries (doc-tests included),
364 passed, 0 failed, 0 ignored (round/sr1410-full-suites.txt). study_round took 44.39 s and study_round_fine 113.47 s.
`cargo test --no-run` for doc_host, photo, scan, scan_core, step_core, vug-view and vugface_core: rc 0, no warning.

Test names, counting the #[test] functions of the four crates from 39b60fe3d to this commit: only additions, none
removed or renamed (round/testnames-diff-sr1410.txt):
- geom_core plan_watch 3;
- fea_core road_cost 2, stop 1;
- volmesh_core octree 2, mesh_stop 1;
- doc_core study_stop 1, study_round 1, study_round_fine 2.

No existing test file was edited in this arc. The one tolerance-free edit is fea_core's `choose_road` unit test, given
the cost argument and two cost-boundary asserts.
