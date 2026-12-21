# VUGSTUDYNAMES (SR1364) — results

Cut 4a64b98b8 (the joined CAD line). Host cargo only, target dir outside the tree, `CARGO_BUILD_JOBS=2`. R143: no
baseline run; while building, the touched and new test binaries by name and `--no-run` of both crates' tests; the full
suites of volmesh_core, fea_core and doc_core run ONCE at SR1371.

## Runs by name (logs beside this file)

| command | rc | result |
|---|---|---|
| `cargo test -p volmesh_core --test durable --test graded_refuse --test general_refuse --test refuse --test graded -- --nocapture` | 0 | 24 passed, 0 failed (3 new) |
| `cargo test -p fea_core --test durable_names --test refuse --test cylinder_fit --test coarse --test loads_refuse --test supports_refuse --test general_bracket -- --nocapture` | 0 | 15 passed, 0 failed (4 new) |
| `cargo test -p fea_core --test stream_peak --test result_bytes --test kirsch_graded --test general_kirsch -- --nocapture` | 0 | 5 passed, 0 failed |
| `cargo build --tests -p fea_core -p volmesh_core` | 0 | every test target of both crates compiles |

Go-red by mutation, each file restored byte-identical (sha256 in the log): gored1-volmesh-durable.txt (the swept road's
re-tag onto the caller's body removed: `every_road_tags_against_the_body_it_was_asked_to_mesh` FAILED), gored2-fea-durable-names.txt
(an index word resolved by its FIRST face, the old rule: `the_general_road_selects_by_durable_words_and_refuses_the_shared_index_word`
FAILED).

## Byte pins (seat condition 5)

`Active::faces` is keyed by the triangle's body face `Id` (8 bytes) where it was keyed by the four-field `Name` (12
bytes, padded): `(Id, [usize; 6])` is 56 bytes, `(Name, [usize; 6])` was 64. Every study's heap and its `Cost.bytes`
fall by 8 bytes per boundary triangle, both by the same amount. No pin is broken; the moves:

| pin | at SR1349 | now | move |
|---|---|---|---|
| stream_peak `PIN_STUDY_PEAK` cantilever h 5 envelope (upper bound 12,025,331) | 12,025,331 | 12,022,515 | -2,816 (352 triangles) |
| stream_peak `PIN_STUDY_PEAK` Lame h 5 envelope (upper bound 2,832,638) | 2,832,638 | 2,831,406 | -1,232 (154 triangles) |
| stream_peak `PIN_STUDY_PEAK` Kirsch h 7.86 PCG (upper bound 16,678,902) | 16,678,902 | 16,667,382 | -11,520 (1,440 triangles) |
| result_bytes largest gap (`PIN_GAP` 0.09), cantilever h 10 T4 envelope | 8.10 % (heap 130,805, Cost 142,334) | 8.14 % (heap 130,101, Cost 141,630) | both -704; the ratio rises 0.04 points |

The mesh (and now its body) is the caller's and is borrowed by the study: `Cost.bytes` bounds the study's own heap
(SR1349's rule) and does not hold it. A caller with ONE byte budget for mesh and study takes `VolMesh::heap_bytes` off
first: doc_core `solve_study` (SR1371).

## The heap a mesh's body adds (fea_core tests/durable_names.rs, printed)

| mesh | elements | heap bytes (`VolMesh::heap_bytes`) | of which the body | body share |
|---|---|---|---|---|
| Kirsch graded 16 per quarter turn (stream_peak's graded16) | 1,941 | 323,388 | 6,516 | 2.01 % |
| Kirsch uniform h 3.93 | 7,992 | 1,257,012 | 6,516 | 0.52 % |
| Lame uniform h 2.5 | 1,944 | 229,956 | 6,084 | 2.65 % |
| cantilever h 3.333 | 3,330 | 416,148 | 6,084 | 1.46 % |

The body is a few kilobytes whatever the mesh size; it is a fixed cost per mesh, not per element.

## Migrated tests (seat condition 8)

Test names: testnames-at-cut.txt and testnames-after-sr1364.txt (every `#[test]` of volmesh_core, fea_core and
doc_core, by file); testnames-diff-sr1364.txt: 7 added, none removed or renamed.

Numeric literals (numeric-literals-diff-sr1364.txt, comments excluded): 6 of 34 modified test files, none a tolerance:
- fea_core tests/cylinder_fit.rs and tests/refuse.rs: `99` (the ghost word's segment index, `ghost.b = 99`) moved into
  `bench::ghost_of` (tests/bench/mod.rs), the same word.
- fea_core tests/general_bracket.rs and tests/general_kirsch.rs: `100` and the operand counts `1` / `2` were the
  `tagged(b, k)` rename (`a += 100 k`) the durable names retire.
- volmesh_core tests/graded_refuse.rs: the `0` is inside the string `"[extrude side 0 99]"`: the Display now spells the
  face word brep_core's way (`side`, lower case) where it printed the Debug `Side`; the assertion checks the word.

## New refusal sentences (pinned in the tests)

- volmesh `AmbiguousFace`: `AmbiguousFace: the size field names the face [extrude side 0 1], which is 2 faces of the body; name one of them by its source word`
- volmesh `NoSuchFace`: `NoSuchFace: the size field names the face [swept extrude 77], which the body does not carry as a side or cap face ([swept extrude 77] is on no face of the body)`
- fea `AmbiguousFace`: `AmbiguousFace: support 0 names the face [extrude side 0 1], which is 2 faces of the body; name one of them by its source word`
- fea `NoSuchFace` (SourceGone): `NoSuchFace: load 0 names the face [swept extrude 77], which the body does not resolve: [swept extrude 77] is on no face of the body`
- fea `NoSuchFace` (NoSuch): `NoSuchFace: load 0 names the face [extrude cap_start 0 99], which the body does not resolve: no face of the body is where the word says`

## doc_core cost, before (seat condition 4)

Measured at the cut before any doc_core edit: `cargo tree -p doc_core -e normal` 19 distinct packages (doc_core
included); a fresh `cargo build -p doc_core` (empty target dir, dev profile, 2 jobs) 14.1 s, rc 0. The after figures
are SR1370's.
