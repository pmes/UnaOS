# SR1428 — the check of a study's peak through the document (doc_core)

FEA-PEAK-ESTIMATE, commit 2 of 4. The proof is doc_core tests/study_peak.rs, run in the dev profile by name.

## What a person's study now does

- `solve_study` / `solve_study_watched` run the study exactly as before. Once its result is whole, the same study is
  made at twice the element size and half the segments per quarter turn, meshed, counted and solved BY ITSELF when that
  mesh has at most `Limits::check_dofs` degrees of freedom.
  - The default is `CHECK_DOFS` 20,000, carried by `Limits::new`; 0 means never by itself (C4).
  - The mesher is capped at a third of that many elements, so a much larger mesh stops at the mesher's estimate; the
    count itself is taken once meshed, before the solve.
- The check runs through the same watch as stage `CheckingPeak`. The bar is held at 1, and the words read "checking the
  peak on a coarser mesh: <the mesher's or the solver's own words>".
- `check_peak(study, solved, limits, tol, third, watch)` is the same check on request, with no degree-of-freedom cap.
  With `third` it adds the mesh at four times the size and a quarter of the segments (C7: on request only).
  - Both levels run under the caller's element and byte caps, the document's caps and fea_core's road rule
    (ENVELOPE_FLOPS).
  - The byte cap is the caller's, less what is held: the study's mesh and its result's byte bound, and for the third
    level the coarser level's too.
- `Solved::peak` is fea_core's `PeakTrust`, a result property. Nothing is written in the document. Every sentence is
  built in fea_core.
- A stop, a refusal or a larger mesh in the check is a sentence of `Solved::peak`, never a `StudyFault`. The study's
  result is the same (C6).

## Measured by tests/study_peak.rs (dev)

| case | study DOF | coarser mesh | check | sentence 2 |
|---|---|---|---|---|
| Lamé h 5 quarter 4, default 20,000 | 1,530 | 315 DOF | Done: D 5.32 %, E 2.07 %, r 1.90 | "the peak changed by 5.32 % from a coarser mesh whose elements are on average 1.90 times as large" |
| the same, raised 1,000,000 | 1,530 | 315 | Done, the same figures | |
| the same, 0 | 1,530 | | Off | "the peak was not checked on a coarser mesh: the automatic check is off; ask for the check" |
| the same, 314 | 1,530 | 315 | Larger { dofs 315, limit 314 } | "... that mesh has 315 degrees of freedom, past the automatic limit of 314; ask for the check" |
| the same, 315 | 1,530 | 315 | Done | |
| the same, stopped at the check's first word | 1,530 | | Stopped | "the check of the peak on a coarser mesh was stopped; the study's result stands" |
| the same, stopped at its second word (inside the coarser mesh) | 1,530 | | Stopped; the watch is never asked again | |
| Lamé h 5 quarter 2 | 1,515 | refused | Refused | "... a mesh at 2 times the element size would have 1 element edges per quarter turn of a curve, under 2 (quarter=2)" |
| Lamé h 5 quarter 8, then on request with a third level | 3,375 | h 10 / 4 and h 20 / 2 | Done, observed rate 5.97, fires nothing | |
| Lamé h 5 quarter 4, third on request | 1,530 | third at quarter 1 | Refused: "the third, still coarser mesh: ..." | |
| Lamé h 5 quarter 8, on request, a byte cap 1 above what the study holds | | | Refused: "that mesh needs N bytes, past the 1 left under the limits while the study's own mesh and result are held" | |

C6: with the check on, off, stopped (at its first word and inside) and refused, the study's result and mesh are
identical by every printed digit. Each `{:?}` string is compared. The refused case is compared with the same study at 0.

The whole file took 8.8 s in dev. Its largest solve is 3,375 DOF (C3).

## The existing tests

- Every `Limits { elements, bytes }` literal in doc_core's tests is now `Limits::new(elements, bytes)`, the default
  check. That is 10 sites in study.rs, study_bench.rs, study_lift.rs, study_round.rs, study_round_fine.rs and
  study_stop.rs. No asserted value moved.
- By name, dev (sr1428-byname-study_stop-study_round.txt):
  - study_stop passed in 16.7 s. Its progress never goes backwards, its stages stay in order and it ends at 1, now with
    "checking the peak on a coarser mesh: ..." last.
  - study_round (run with SR1429's assertion already in place) passed. Its wall time went from 44.4 s to 60.3 s with its own automatic check (the round hole's coarser
    mesh: Done, D 6.18 %, E 4.67 %), inside the test's 120 s guard.

## Go-reds (sr1428-gored-*.txt), each run by name and reverted

- **limit-ignored** (the automatic check given no cap): the automatic-check test fails at 314 (it checked anyway).
- **stop-misread** (a stop inside the check read as Off):
  - The first run stayed GREEN (sr1428-gored-stop-misread-first.txt): the only stop in the test came at the check's
    first word, before the mapping.
  - A stop at the second word was added. Rerun, the test fails ("left: Unchecked(Off)").
- **third-ignored** (the third level never made): the third-level test fails (rate None).
- **held-not-taken** (the check's byte cap not reduced by what the study holds): the third-level test fails (the
  squeezed check ran).
