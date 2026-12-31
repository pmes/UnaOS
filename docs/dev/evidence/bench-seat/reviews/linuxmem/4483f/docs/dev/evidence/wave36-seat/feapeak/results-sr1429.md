# SR1429 — the proofs through the document

FEA-PEAK-ESTIMATE, commit 3 of 4. fea_core's own proofs (coverage, the threshold, the growth rule, the words) went in
with SR1421 (results-sr1421.md). This commit adds the two cases that must hold for a person's document.

## A sharp inside corner through the document (doc_core tests/study_peak.rs)

The L-bracket is written as a document: arms 10 wide and 60 long, extruded 10, the end of the vertical arm fixed by
`[swept extrude l4]`, 100 N down on `[swept extrude l1]`, `h=5`.

| | figures | singular | sentences |
|---|---|---|---|
| automatic check (coarser mesh h 10, 1,017 DOF) | D 15.3 %, E 29.1 %, r 2.07 | InsideCorner at (10, 10, 2.5), 270 degrees | one, no digit |
| on request with a third level (h 20) | the same, and an observed rate of −4.52 | InsideCorner (the static rule comes first) | one, no digit |

The sentence: "the highest stress is at a sharp inside corner, where the stress grows as the mesh is refined; it is not
a reliable number: round the corner or read the stress a little away from it". The figures stay in `PeakTrust` and are
never said.

By name, dev: 6,900 DOF, 2.5 s (sr1429-byname-corner.txt).

## The round-hole bar checks itself (doc_core tests/study_round.rs, the assertion added)

The SR1410 cantilever with a round hole r 2, h 5, quarter 4: 53,580 DOF on PCG. Its coarser mesh (h 10, quarter 2,
general road) is under the default 20,000 degrees of freedom, so the check runs by itself:

- Done: the companion's peak 82.27 MPa against 87.69, D 6.18 %, A 3.04 %, C 4.67 %, E 4.67 %, r 1.74.
- "the peak changed by 6.18 % from a coarser mesh whose elements are on average 1.74 times as large";
- "the peak is estimated to be within 4.67 % of the converged value".

This study has no reference value, so these figures are what it says, not a coverage claim. Dev wall time is 60.3 s
with the check (44.4 s before it), inside the test's 120 s guard. It is an existing test, not a new one (C3).

## Go-reds (sr1429-gored-*.txt), each run by name and reverted

- **corner-off** (fea_core's inside-corner rule disabled): the document's L-bracket reads singular None, and the test
  fails.
- **default-10000** (`CHECK_DOFS` 10,000): the round hole's coarser mesh is past it (the mesher stops at its estimate:
  Larger { dofs: None, limit: 10000 }), and the test fails ("the round hole checks its own peak").
