# SR1386 VUGSTUDYLIFT: the operand lift in brep_core's face resolver

Branch exec-rmbp-vugstudy, from 8b8eb03c1. Design: design-lift.md (MEASURE: PASS with six conditions; condition 1 is
this file's pin list; conditions 2 and 3 are tested here at brep level and again through the document in SR1388).

## The rule (unaos/libs/cad/brep_core/src/names.rs, `Brep::face_matches`, the one place)

Strict first: every word that resolved at 8b8eb03c1 resolves to the same face (the strict match is tried first and
returned whenever it finds a face). Then:

| word | strict finds | answer |
|---|---|---|
| source word | none | faces whose src, or an `also` part, equals the word once every OUTER `[operand 0 ..]` is peeled off both (`strip0`); one = the face, several `Ambiguous`, none `SourceGone` (the word as written) |
| index word | several | the body's own lineage (peeled src not `[operand k>=1 ..]`); one = the face; several `Ambiguous` with that count; none = `Ambiguous` with every match |
| piece word | (its `of` as a source word) | of those faces, the one whose ring (sources of the faces it shares an edge with, peeled, sorted, no repeats) equals the word's ring, peeled; else `NoSuch` / `Ambiguous` |

`[operand 1 ..]` is never peeled. `face_ref` is unchanged. Edges and vertices are unchanged (owed VUG-BREP-NAMES-EDGE-LIFT).

## Condition 1: every test in the tree that asserts a face refusal from `resolve_face`, before -> after

Searched: every `tests/*.rs` under the tree for `Ambiguous` / `SourceGone` (rg), then read each site.

| file:line (at 8b8eb03c1) | word | before | after | why |
|---|---|---|---|---|
| brep_core/tests/names.rs:354 | split pieces' `face_ref` | `Ambiguous` 2 | `Ambiguous` 2 | `face_ref` unchanged (a split piece mints no SOURCE word) |
| brep_core/tests/names.rs:356 | `[operand 0 C]` on the slot | `Ambiguous` 2 | `Ambiguous` 2 | strict finds two |
| brep_core/tests/names.rs:397 | `swept 12` redrawn as 20 | `SourceGone` | `SourceGone` | entity 12 is on no face, peeled or not |
| brep_core/tests/merge.rs:113-130 | every fixture's mint | counts | same counts (test passes) | `face_ref` unchanged |
| brep_core/tests/merge.rs:513 | B's top on two faces | `Ambiguous` 2 | `Ambiguous` 2 | strict finds two |
| brep_core/tests/pattern.rs:250 | `[operand 1 [instance k ..]]`, count < k | `SourceGone` | `SourceGone` | operand 1 never peeled |
| fea_core/tests/durable_names.rs:48 | `[extrude side 0 1]` on the L union | `AmbiguousFace` 2 | MOVES: A's x = 40 end; the study holds | B is the joined tool (`[operand 1 ..]`); the word was written for the body, whose face it names. The refusal and its pinned sentence (PIN_AMBIGUOUS, unchanged) are kept by splitting A's end with a slot: two faces of the lineage |
| fea_core/tests/durable_names.rs:93 | `[swept extrude 77]` | `SourceGone` | `SourceGone` | never swept |
| volmesh_core/tests/durable.rs:88 | `[extrude side 0 1]` sizing the L union | `AmbiguousFace` 2 | MOVES: sizes A's end, bit for bit as `[operand 0 [swept extrude 1]]` does | as above; PIN_AMBIGUOUS kept on the slotted union |
| volmesh_core/tests/durable.rs:105 | `[swept extrude 77]` | `SourceGone` | `SourceGone` | never swept |
| doc_core/tests/study.rs:210 (PIN_FIX line 1) | `[extrude side 0 0]` on the holed plate | `AmbiguousFace` 2 | MOVES: the plate's y = 0 side (asserted by its vertices); the line leaves PIN_FIX | the hole's wall carries the Name as operand 1 |
| doc_core/tests/study.rs:214 (PIN_FIX line 2) | `[swept extrude s1l4]` after the hole | `SourceGone` | MOVES: the plate's x = 0 end, the statement text byte-identical; the line leaves PIN_FIX | the defect this arc fixes |
| doc_core/tests/study.rs:224 | groove `[operand 0 [extrude cap_end 0 0]]` | `AmbiguousFace` 2 | `AmbiguousFace` 2 (its card text moves in SR1387: piece words) | strict finds two |
| doc_core/tests/study.rs:233 | trimmed `[operand 0 [swept extrude s1l2]]` | `SourceGone` | `SourceGone` | the end is cut away |
| doc_core/tests/study.rs:237 | `[swept extrude s1l9]` (never declared) | `SourceGone` | `SourceGone` | |
| doc_core/tests/study.rs:254 | `[operand 1 [instance 2 ..]]` at n 2 | `SourceGone` | `SourceGone` | operand 1 never peeled |
| doc_core/tests/names.rs:170, 183, 481; doc_core/tests/bool.rs:522; doc_core/tests/names.rs:591, 603; doc_core/tests/pattern.rs:201; vugface_core/tests/edgeref.rs:274 | EDGE words | | unchanged | edges keep the strict rule |

Test names: none renamed; tests/lift.rs adds 7.

## Runs by name (R143), all from the repo root, load < 6 before each

- brep_core tests/lift.rs 7 passed; tests/names.rs 12 passed; tests/merge.rs 20 passed; tests/pattern.rs 10 passed;
  tests/bool.rs 7 passed.
- fea_core tests/durable_names.rs 4 passed; volmesh_core tests/durable.rs 3 passed.
- doc_core tests/study.rs 4 passed; tests/bool.rs 15; tests/names.rs 13; tests/pattern.rs 11 passed.
- vugface_core tests/edgeref.rs 9 passed (not edited; its assertion is an edge word).

## Go-reds (each applied, run, reverted; logs sr1386-gored-*.txt)

- lift off (`lifts(..) && false`): 4 of 7 fail (the word before a boolean, operand 0 peeled, split / removed now
  `SourceGone`, the piece survival).
- lineage off (`!own.is_empty() && false`): 1 fails, the index word (left `Ambiguous` 2, right `Ok(2)`).
- piece ring off (`== want || true`): 2 fail (each piece's own word; never the other piece).

## Piece words measured (tests/lift.rs, the 40 x 20 x 4 plate, groove x 15..25)

    piece at x 7.5:  [piece [operand 0 [extrude cap_end 0 0]] [touch [operand 0 [swept extrude 10]] [operand 0 [swept extrude 12]] [operand 0 [swept extrude 13]] [operand 1 [swept extrude 23]]]]
    piece at x 32.5: [piece [operand 0 [extrude cap_end 0 0]] [touch [operand 0 [swept extrude 10]] [operand 0 [swept extrude 11]] [operand 0 [swept extrude 12]] [operand 1 [swept extrude 21]]]]

Condition 2 at brep level: an unrelated pocket and the groove moved: each word is its own piece. A second groove splits
one piece: that word refuses `NoSuch`, the other is still its own piece. The groove removed: both refuse `NoSuch`, and the
piece's source names exactly one face (the unsplit top). Two pieces with one source and one ring (set by hand; no
document builds it, because a round groove across a disc is a cylinder crossing a cylinder, which brep_core refuses
`NotClosedForm` at src/surface.rs:189): neither piece mints, `Ambiguous` 2.
