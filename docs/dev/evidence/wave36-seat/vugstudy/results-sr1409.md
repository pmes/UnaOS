# SR1409 FEAROUNDHOLE: a study meshes the general road at grade 1.6 and can be watched and stopped

Branch exec-rmbp-vugstudy, commit 3 of 4. doc_core only (src/study.rs, src/lib.rs; tests/study_stop.rs new).

## What changed

- `STUDY_GENERAL_GRADE` = 1.6: the grade `solve_study` meshes the GENERAL road at. volmesh_core's `DEFAULT_GRADE` 1.3
  stays the swept road's and every direct caller's, so no swept-road pin can move. Measured at the design, on the
  round-hole cantilever (h 5, 4 per quarter turn, SR1408's octree): grade 1.3 gives 20,851 tetrahedra, 1.6 gives
  11,823, and 2.0 is worse (23,460). SR1410's proof solves it.
- `solve_study_watched(study, limits, tol, watch)` and `Progress { stage, fraction, words }`:
  - Stages: meshing, assembling, factoring or iterating, recovering.
  - The whole study's fraction never decreases and ends at 1. The spans are meshing 0..0.1, assembling 0.1..0.2, the
    solve 0.2..0.9 and recovering 0.9..1.
  - The words carry the mesher's round and step, and fea_core's percentage and, on the direct road, its predicted work.
  - The swept road is reported at its start and end only.
- `StudyFault::Stopped { study, line, stage }`, for example: "Stopped: study t1 (line 23) was stopped while meshing; it
  holds no result".

## tests/study_stop.rs (one test in its own binary, counting allocator, dev profile)

- **A full solve** of the square-hole cantilever (general road): 228 progress calls, stages in order, the fraction
  never decreasing and ending at 1. Words such as "meshing (round 1: the surface)" and "factoring the stiffness (the
  direct solve), 40 % (about 6.9e8 multiply-adds: seconds)".
- **A stop inside a mesher round** (the first "inserting points"): Stopped, meshing. It returned 0.0002 s after the
  stop, was never asked again, and the heap was back to its pre-call level once the refusal was dropped. The heap is
  read before anything is printed, because the harness's captured output is itself a heap buffer.
- **A stop inside the envelope factor** (the plain cantilever, swept road): Stopped, factoring; 0.0000 s, never asked
  again, the heap back to its pre-call level.

## Runs by name

doc_core: study_stop 1, study 5, study_bench 7, study_lift 6, all passed. study_lift and study_bench's general-road
studies carry no curved face, so their field is uniform and the grade cannot touch them.

## Go-red

The mesher watch made to ignore the caller: study_stop fails, because the stop inside a mesher round was not obeyed.
