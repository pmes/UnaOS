# SR1388 VUGSTUDYLIFT: the proof through the document

Branch exec-rmbp-vugstudy, commit 3 of 3. doc_core tests/study_lift.rs (6 tests, new). The full suites ran once at this
commit (R143).

## The proof (condition 5): the SR1371 cantilever, every word AS WRITTEN

The base is the 10 x 10 x 100 steel-s235 bar. The root is fixed by `[extrude cap_start 0 0]`. A roller holds the x = 0
side by the source word `[swept extrude s1l4]`. The tip carries 100 N down by `[extrude cap_end 0 0]`. The study is at
h 5, quarter 4. Every body is meshed on the general road, the plain bar included: its `sweep` is cleared, so both sides
of each comparison use one mesher. Measured (sr1388-study-lift-byname.txt):

| edit | words | measured | asserted |
|---|---|---|---|
| none (plain, general road) | all resolve | energy 9.459832 N mm, tip 0.189197 mm, peak von Mises z 45..55 33.1030 MPa | |
| square hole through the web, x 3..7, z 48..52 (2606 T10) | all resolve, the text byte-identical | energy 9.795468 (+3.5480 %), tip 0.195910, peak 65.2603 MPa | energy up; tip down further; peak >= net section M c / I_net = 50 MPa; plain < 50 there |
| boss joined on top, x 2..8, y 10..14, z 20..80 (3380 T10) | the root's and tip's index words are also the boss's caps (2 faces each): the bar's own lineage answers | energy 7.198517 (-23.9044 %), tip 0.143971 | energy down; tip less |
| the hole patterned 3 times along z (2562 T10) | all resolve | energy 10.017765 (+2.2694 % over one hole) | energy up |
| a cut removing the tip, z 95..105 | NoSuchFace at the tip's line ONLY (index word); SourceGone with the source word `[operand 0 [extrude cap_end 0 0]]`; the root's index word, also the cutter's z = 95 face, is the bar's root | | the one failure, PIN_TIP |
| a groove across the root, x 4..6 | AmbiguousFace at the root's line only: two DISTINCT piece words, each 40.0 mm^2, each touching its own side and groove wall (PIN_GROOVE) | either word written in solves: tip 0.231412 (root x 0..4), 0.230346 (root x 6..10) | each piece is its own side; the same word after the web hole is the same piece; the groove removed: NoSuchFace "the piece .. is not split off any more: its face is one face again, [extrude cap_start 0 0]" (PIN_UNSPLIT) |
| `[operand 0 [swept extrude s1l4]]` with the hole, then the hole removed (condition 3) | one statement text | the x = 0 side both ways | |

## Departures, measured

The hole is SQUARE, not round. A round hole r 2 grades the general mesh to 27312 tetrahedra at h 5 (quarter 4), and
its dev-profile solve did not finish in 30 minutes. It was stopped in fea_core's envelope factorization, by backtrace.
The square hole has the same net section.

The proof runs at h 5, the h of SR1371's P4, not 10/3. At h 10/3 a 4 mm boss meshed to 27102 tetrahedra, whose solve
also did not finish in 30 minutes. A plain 10 x 15 box made by the same join meshed to 33953. The general mesher's
element count jumps when a dimension is not a multiple of h; that is the mesher's, owed and not this arc's. The whole
binary runs in 47 s.

## Go-reds (study_lift, each applied, run, reverted)

- brep_core's operand lift off: 6 of 6 fail (sr1388-gored-lift-off.txt).
- the lineage filter off: 3 fail, the boss, tip-cut and groove tests (sr1388-gored-lineage-off.txt).
- the piece words off (fix-card candidates through face_ref only): 1 fails, the groove (sr1388-gored-piece-off.txt).

## The full suites, once (R143)

`cargo test -p brep_core -p doc_core -p fea_core -p volmesh_core --no-fail-fast`: 99 test binaries (doc-tests
included), 424 passed, 0 failed, 0 ignored (sr1388-full-suites.txt). `cargo test --no-run` built doc_host, photo, scan,
scan_core, step_core, vug-view and vugface_core with rc 0 and no warning (sr1388-norun.txt).

Test names, counting the #[test] functions in tests/ and src/ of the four crates (testnames-diff-sr1388.txt): 410 at
8b8eb03c1, 424 now. The 14 added are brep_core lift.rs 7, doc_core study.rs 1 and doc_core study_lift.rs 6. None was
removed or renamed.

No tolerance changed (numeric-literals-diff-sr1388.txt). In the existing test files touched, literals were only added
(new fixtures and pinned sentences); the one removal is study.rs's two `line 18` pin lines, which left PIN_FIX (named
in SR1386).

## Condition 6b

Before each of the three commits, `cargo metadata --offline --locked --format-version 1` returned rc 0. After each,
`git status --short Cargo.lock` was empty. No manifest changed in this arc.

The SR1370 slip cannot recur silently. It came from staging by name after a manifest change. Each commit body now
quotes both checks, and a manifest change without its lock fails `--locked`.
