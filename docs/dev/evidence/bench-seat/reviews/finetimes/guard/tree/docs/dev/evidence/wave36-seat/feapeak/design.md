# FEA-PEAK-ESTIMATE — design (executor vugstudy, tip 10a0d1d99; ledger SR1421, then SR1428-SR1430)

## ALIGN
(a) CODEX §2 Vug (3D); Peter 2026-12-03 "materials analysis so that designs can be tested in software": the peak stress
is the number a person acts on, so the study says how far it can be trusted, and says when it cannot be (a singular
peak). Seam shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104: the statement is computed in ONE place, fea_core (pure: two results and their
meshes in, the statement out; it never meshes). doc_core runs the second solve through the SR1409 seam because only
doc_core meshes. Nothing is written in the document: it is a result property. No face, kernel or brep change; no new
crate.
(c) Kept: BP-vug-1/2/4/6; Cost.bytes bounds the heap; the SR1410 wording ("the recovered and reported peaks agree within
X", never a bound) is the floor this arc builds on. vug.md: the VUGFEAESTIMATE clause gains the peak statement.
(d) LAWS §3/4/5/8, R131, R143, the load rule (the wrapper for every run).

## MEASURED (release, load < 6 at each start; three meshes per halving of h,
4 segments per quarter turn doubling with it)

The reported peak (max nodal von Mises) per level, and its true relative error against the reference:
- Lamé: exact 233.33 MPa (open ends, plane-stress Lamé exact in 3D).
- Kirsch: Heywood's gross 303.2 MPa (a fit, ±~1 %; its finest level ran out of memory).
- Lug: the finest level, h 1.25 / 16.

| fixture | h | DOF | peak (MPa) | true error | A: Richardson, p = 2 | B: peak_gap | C: patch gap |
|---|---|---|---|---|---|---|---|
| Lamé | 10 | 315 | 247.04 | 5.87 % | — | 6.10 % ✓ | 6.89 % ✓ |
| Lamé | 5 | 1,530 | 234.55 | 0.52 % | 1.77 % ✓ | 2.60 % ✓ | 2.07 % ✓ |
| Lamé | 2.5 | 9,558 | 233.87 | 0.23 % | 0.097 % ✗ | 0.25 % ✓ | 1.83 % ✓ |
| Lamé | 1.25 | 66,453 | 233.71 | 0.163 % | 0.022 % ✗ | 0.034 % ✗ | 0.22 % ✓ |
| Kirsch | 20 | 2,484 | 253.17 | 16.5 % | — | 10.9 % ✗ | 11.2 % ✗ |
| Kirsch | 10 | 8,361 | 291.85 | 3.7 % | 4.4 % ✓ | 4.8 % ✓ | 5.0 % ✓ |
| Kirsch | 5 | 31,941 | 306.77 | 1.2 % | 1.6 % ✓ | 1.1 % ✗ | 1.85 % ✓ |
| lug | 10 | 2,115 | 268.89 | 11.1 % | — | 9.1 % ✗ | 20.8 % ✓ |
| lug | 5 | 6,246 | 298.59 | 1.27 % | 3.3 % ✓ | 2.9 % ✓ | 4.8 % ✓ |
| lug | 2.5 | 18,270 | 302.33 | 0.03 % | 0.41 % ✓ | 0.53 % ✓ | 1.65 % ✓ |
| round-hole bar (grade 1.6) | 10 / 5 | 11,028 / 53,580 | 84.02 / 88.92 | no reference for this study | 1.8 % | 1.0 % | 4.7 % |

The candidates:
- **A, two-level Richardson** (SR1335's `extrapolate`, fine = the study, coarse = 2h). Covers 5 of 7: on Lamé the
  error plateaus near 0.16 % while the level differences shrink at h², so the h² assumption under-states it.
- **B, `peak_gap`.** Covers 7 of 10: a consistency measure, as SR1410 found.
- **C, the patch gap.** The largest |vm(recovered) − vm(reported)| over the nodes of the elements holding the peak
  node, over the peak. Free: no second solve. Covers 9 of 10, missing only Kirsch's coarsest level (11.2 % against
  16.5 %).
- **D, the peak under a local refinement of the peak's face (h / 2 there).** Rejected:
  - the raw difference covered 0 of 4 on Lamé;
  - it changed nothing on the lug (its hole was already at the curvature size);
  - it cost 623 s on Kirsch at h 5.
- **max(A, C)** covers every level where A exists (9 of 9).

Cost of A: the companion is the COARSER level (2h, half the segments per quarter turn), about 1/8 of the elements.
Measured companion against study: Lamé 0.05 s / 1.02 s, Kirsch 0.57 / 2.06, lug 0.25 / 1.58, round hole 0.68 / 12.6:
5 % to 33 % of the solve.

SINGULAR PEAKS:

| fixture | peaks by level (MPa) | differences | shrink per halving | location |
|---|---|---|---|---|
| L-bracket, re-entrant edge at (10, 10) | 34.26, 40.45, 58.09 (the 4th level ran the machine out of memory) | 6.2, 17.6 | 0.35: they GROW | closes in on the edge: (10, 15) → (10, 12.5) → (10, 10.62) |
| clamped cantilever root | 56.0, 60.9, 60.7 | | | jumps; flagged `on_support` at every level (SR1335's rule; its averaged peak barely grows, so growth alone would miss it) |
| Lamé (convergent) | | | 18, 4.3 | |
| Kirsch (convergent) | | | 2.6 | |
| lug (convergent) | | | 7.9, 40 | |

Two levels alone cannot separate them: Kirsch's coarse step grows 15 %, like a singular one.

## THE STATEMENT (fea_core, pure: `peak_trust(fine, coarse: Option<..>, third: Option<..>)`)
1. Always, free: C as "the recovered and reported peaks agree within X % on the peak's elements". Never "error",
   "bound" or "accurate".
2. When a coarse companion ran: "the peak changes by at most Y % between this mesh and one twice as coarse", with
   Y = max(A, C), the figure measured to cover 9 of 9.
3. SINGULAR, two rules; either one makes it say: "the highest stress is at a sharp corner (or a clamp, or a point load)
   and grows as the mesh is refined; it is not a reliable number: round the corner or read the stress a little away from
   it." No number is given as trusted.
   - **Static, free.** The peak node lies within one element of a re-entrant edge (two faces meeting at more than 180°
     inside the body, read from `VolMesh::body`), of a Fixed or Point support (SR1335's `on_support`, kept), or on a
     load face smaller than one element.
   - **Dynamic, with a third level.** The level differences do not shrink: the finer one at least 1/√2 of the coarser,
     i.e. observed p ≤ 0.5. The L-bracket reads 0.35; every convergent fixture 2.6 or more.
4. A peak that MOVED between levels (SR1335's `Moved`) says the peak is at different places on the two meshes and gives
   no figure.

## WHEN THE SECOND SOLVE RUNS (doc_core, through SR1409's seam; stage `CheckingPeak`, "checking the peak on a coarser mesh")
- **Automatically** when the companion is cheap by the new plan: its volmesh estimate (`general_estimate` / the swept
  road's count) is at most 20,000 DOF. That is about 1 s in release (measured 0.25 to 0.68 s at 6k to 11k DOF) and about
  10 s in dev.
- **On request otherwise:** `check_peak(solved, ..)` through the same progress / stop seam. A stop drops only the check;
  the study's result stays.
- **Impossible companions** (2h refused `MeshTooCoarse`, or half the segments under 2): the statement says the check
  could not be made and keeps the free figure.
- **Meanwhile** a person sees the free figure (1.), worded as SR1410 fixed it, plus the static singular rule's sentence
  when it fires.
- The dynamic rule needs a third level (4h), run only on request: it is the confirming check, not the default.

## WHAT THE DOCUMENT HOLDS
Nothing: a result property (`Solved::peak`, doc_core; fea_core `PeakTrust`). A person's study statement is unchanged; no
key is read or written.

## PROOF AND GO-REDS (doc_core and fea_core tests; levels as measured, release figures recorded, dev-run tests kept to
the cheap levels)
- Coverage, asserted per level against the reference:
  - Lamé (exact) at h 5 / 2.5 with a companion: max(A, C) covers the true error;
  - Kirsch (Heywood, ±1 % stated) at h 10 / 5;
  - lug at h 5 / 2.5 (reference: its h 1.25 level, pinned from this measurement, 302.42 MPa, not re-solved in the
    suite).
- Singular:
  - the L-bracket fires the static rule at h 5, and the dynamic rule at 10 / 5 / 2.5 (p 0.35 against 0.5);
  - the clamped cantilever fires the support rule;
  - Lamé, Kirsch and the lug fire neither.
- The automatic rule: the Lamé study at h 2.5 (companion 1,530 DOF) checks itself; the round-hole bar at h 5 (companion
  11,028 DOF) checks itself; a study whose companion estimate is past 20,000 does not, and says how to ask.
- The seam: a stop during `CheckingPeak` returns the study's result with the check marked not made, holding nothing of
  the check.
- Go-reds:
  - C off: Lamé h 1.25's coverage fails;
  - the static rule off: the L-bracket at h 5 reads as a number;
  - the dynamic threshold at 0: the L-bracket's dynamic rule stays silent;
  - the automatic rule off: the round hole does not check itself.
- Pins that move: none expected. The new fields are additive, and the SR1410 sentences stay; a `Solved` built in tests
  gains a field, listed before the commit if any test builds one.

## COMMITS
1. SR1421 fea_core: `PeakTrust` and `peak_trust` (C, A over SR1335's `extrapolate`, the static and dynamic singular
   rules, `Moved`), the words; fea tests on the swept fixtures.
2. SR1428 doc_core: the companion mesh (2h, half the segments) and its solve through the seam, the automatic rule,
   `check_peak` on request, `Solved::peak`.
3. SR1429 the proof tests (doc_core: the L-bracket and the round hole through a document; fea_core: Lamé, Kirsch, lug,
   cantilever).
4. SR1430 the full suites once (geom, volmesh, fea, doc), --no-run for dependents, the evidence.
NOT: brep_core, vugface_core, vug-view, kernel. Owed: FEA-FIELD-ONE stays (C uses both fields, choosing none).

## The deps gate, 34 -> 35
deps-audit (tools/deps-audit/run.py) compares each lockfile resolution with crates.io's LIVE sparse index. It caches
under tools/deps-audit/.cache/index, and all 90 entries were refetched at 2026-12-16 17:43. So the count moves when an
upstream crate publishes, not when a manifest changes. It read 34 at SR1409's gate run (2026-12-14 23:22 UTC) and 35 at
SR1410's (2026-12-16 17:44). My gate logs kept only the summary line, and no committed full list is newer than the 25
the vugvolmesh evidence records, so the crate that newly fell behind cannot be named from the logs. Running
`run.py --check` once more and comparing with the next run's list would name the next one. Not fixed.
