# VUGSTUDYDOC (SR1370) — results

The study is part of the document (plan arc D4). doc_core gains the `material`, `study`, `support` and `load`
statements (lib.rs module doc table), the reader's ONE word road shared by edge and face words (`one_word`, the former
per-word body of `edge_words`), the writer's arms, the replay step `studies` (replay.rs) producing a typed `StudyOut`,
the faults `Material`, `NoSuchFace`, `AmbiguousFace`, `BadFaceWord`, the read refusals `SecondMaterial`, `NoMaterial`,
`LoadKind`, `face_word`, and `Display` for `Refusal` and `Failure`. doc_core gains the dependencies material_core,
volmesh_core and fea_core (the cost is measured at SR1371, seat condition 4).

## Runs by name

| command | rc | result |
|---|---|---|
| `cargo test -p doc_core --test study -- --nocapture` | 0 | 4 passed, 0 failed (new) |
| `cargo test -p doc_core --test names --test bool --test pattern --test param` (the edge-word reader and the sweep road refactored) | 0 | 52 passed, 0 failed |
| `cargo test --no-run -p doc_core` | 0 | every doc_core test target compiles |

Go-red: gored3-doc-study.txt (a face word naming several faces mapped to `NoSuchFace`: `what_an_edit_does_to_a_study_face_is_a_fix_card` FAILED; restored byte-identical).

## What an edit does to a study's face (tests/study.rs, measured)

| edit | result at the support's line |
|---|---|
| a cut keeps the face | `[operand 1 [swept extrude s2o]]` resolves; `[extrude side 0 0]` (the cutter side and the plate's first side share it) `AmbiguousFace` count 2 |
| a cut added after the word was written | `[swept extrude s1l4]` `SourceGone` (entity s1l4): brep_core wraps a kept face's source in its operand, so a word written for the plain body does not resolve after a boolean; the card offers the body's words (owed STUDY-NAMES-OPERAND-LIFT) |
| a groove splits the top face | `[operand 0 [extrude cap_end 0 0]]` `AmbiguousFace` count 2 (VUG-BREP-NAMES-SPLIT owed) |
| a cut removes the x = 100 end | `[operand 0 [swept extrude s1l2]]` `SourceGone` (entity s1l2) |
| the sketch entity is gone | `[swept extrude s1l9]` `SourceGone` (entity s1l9, as written) |
| a pattern count drops below the instance | `[operand 1 [instance 2 [swept extrude s2o]]]` resolves at count 4 and 3, `SourceGone` at 2 |
| a flush join merges the tops (and their collinear edges) | `[operand 0 [extrude cap_end 0 0]]` and `[operand 1 [extrude cap_end 0 0]]` resolve to the ONE merged face; the study replays |

A study with any failing support or load is not in `Replay::studies` (the `program` rule); the failing statement is
in `failures` at its own line, the fix card's road (vugface_core reads `SourceGone` today; the face words of
`NoSuchFace` / `AmbiguousFace` are F4's to offer).

## Pinned sentences

Read refusals (tests/study.rs `PIN_READ`), e.g.:
`line 25, column 13: NoMaterial: study t1 is of body u, which has no material (a has steel-s235, b has al-6061-t6; a joined, cut or mirrored body takes none of theirs); write `material <id> of=u lib=<library id>` before the study`.
Replay failures (`PIN_FIX`), e.g.:
`line 20, hold: SourceGone: the word [operand 1 [instance 2 [swept extrude s2o]]] (entity s2o) is on no face of the body (a later edit removed it, or its entity is gone)`.
