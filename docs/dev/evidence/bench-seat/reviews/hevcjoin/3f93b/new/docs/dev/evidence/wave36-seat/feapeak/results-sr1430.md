# SR1430 — the full suites once (R143), and the arc against its MEASURE conditions

FEA-PEAK-ESTIMATE, commit 4 of 4, branch exec-rmbp-vugstudy, at 848e07ab2 (SR1429). No source changed after that
commit.

## The suites

C8's load wait was applied before each run: the 1-minute and 5-minute load under 6, at least 6000 MB available.

| run | load at start | result |
|---|---|---|
| `cargo test -p geom_core -p volmesh_core -p fea_core -p doc_core` (dev, once) | 1-min 3.78, 5-min 5.91, 15,432 MB | rc 0 in 1,438 s: 376 passed, 0 failed, 1 ignored (sr1430-full-suites.txt) |
| `cargo test --no-run` for every workspace member that depends on fea_core or doc_core: vugface_core, vug-view, doc_host, scan, photo | 1-min 3.51, 5-min 3.27 | rc 0, no warning (sr1430-norun.txt) |

Per crate:

| crate | passed | ignored |
|---|---|---|
| geom_core | 63 | 0 |
| volmesh_core | 58 | 0 |
| fea_core | 97 | 1: peak_trust's Kirsch h 5 level, which passed in release (sr1421-kirsch-h5-release.txt) |
| doc_core | 158 | 0 |

## MEASURE: PASS conditions, where each is met

- **C1. Every number is literally what its words say.**
  - `PeakTrust` carries A (`richardson`), C (`patch_gap`) and D (`changed`) as separate fields, with E = max(A, C)
    (`estimate`). The sentences are built only in fea_core `PeakTrust::sentences`:
    - "the peak changed by D % from a coarser mesh whose elements are on average r times as large" (the measured ratio,
      not "twice");
    - "the peak is estimated to be within E % of the converged value";
    - "the recovered and reported peaks agree within C % on the elements around the peak".
  - "within" figures are rounded up, "changed by" to nearest. "at most", "bound" and "accurate" never appear
    (asserted).
  - See results-sr1421.md.
- **C2. Known misses are recorded.**
  - Kirsch h 20 under C, Lamé h 1.25 under A and D, Lamé h 2.5 under A: in results-sr1421.md, and named in
    tests/peak_trust.rs's doc comment.
  - The coverage test asserts exactly Lamé h 5 and 2.5, Kirsch h 10 (h 5 `#[ignore]`) and the lug h 5 and 2.5.
- **C3. The machine.**
  - No test or probe solved past what had already run safely. The largest new solve is 18,270 DOF (the lug at h 2.5,
    22 s dev); the largest per test is listed in results-sr1421.md and results-sr1428.md.
  - No new test is over 60 s dev. Kirsch h 5 is `#[ignore]` with its measured figure in the ignore note.
  - The L-bracket's three peaks are pinned constants, tested through the pure `grows`.
  - The existing study_round grew from 44.4 s to 60.3 s with its own check (results-sr1429.md).
- **C4. The automatic threshold is a caller value.** `Limits::check_dofs`, with `CHECK_DOFS` 20,000 by
  `Limits::new`. Pinned: the default, 0 (off), a raised 1,000,000, a lowered 314 (past the coarser mesh's 315) and
  exactly 315 (results-sr1428.md).
- **C5. The re-entrant rule has a stated angle.**
  - The threshold is 180 + `INSIDE_CORNER_DEG` 20 degrees, read from the quadratic normals.
  - Measured at 2 per quarter turn, every curved wall reads at most 181.6 (flat facets 225), and the sharp corner
    reads 270.
  - The round-hole bar, Lamé, Kirsch, the lug and the rounded L-bracket fire nothing; the sharp one fires
    (results-sr1421.md).
- **C6. A stop or a failed companion never changes the result.** The result and mesh are identical by every printed
  digit with the check on, off, stopped (at its first word and inside the coarser mesh's work) and refused. A failed
  check is a sentence, never a `StudyFault` (results-sr1428.md).
- **C7. The 4h level** is on request only (`check_peak(.., third: true, ..)`), under the same caps, the document's caps
  and fea_core's road rule. The byte cap is less what the study holds, and refuses in words when exhausted
  (results-sr1428.md).
- **C8.** Tests ran by name while building; the CAD crates' suites ran once, here, through the load wait. The
  evidence is in this directory: design.md (the design as sent) and the full tables in results-sr1421.md.

## What the arc leaves owed

- **The point-load rule.** `Singular::SmallLoad` (a face load on a face smaller than one element) is implemented and
  documented, but no fixture proves it fires. Its go-red is owed with a fixture that puts the peak under a small loaded
  face.
- **FEA-FIELD-ONE.** Choosing one reported field stays owed. The patch gap reads both fields and chooses neither.
- **FEA-SCALE.** Stays owed.
