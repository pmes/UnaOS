# NOSEL-VERBS-ALL NV4 (SR1392): changed expectations and behaviour

What moves (MEASURE: PASS, released on the seat's word; for-peter.md "The transition at the nearest cut"): `kind` and `ease`
with nothing selected step THE transition at the edit at or nearest the playhead on the target tracks (SR1356's
`EditorState::acting_cut`: the two edits bounding the playhead per track, the earlier on a tie), one undo step, nothing selected
after; the note names the cut (`face::notes::acted_tail`: ` on V1 cut at 00:00:00:10`). With no transition in reach they refuse
exactly as before (`Transition`).

The owed list is gone: tests/nosel.rs `NOSEL_VERBS_ALL` (78 at SR1356, 2 at SR1391) is deleted, and
`striahostroads_nosel_verbs_all_is_exact` becomes `strianosel_every_editor_word_has_a_row`: every one of the 289 `face::words`
Editor rows has a NOSEL row, so an Editor word added without one goes red (go-red: gored-NV4.txt).

Pins, old -> new (every red of the whole timeline_core and stria binaries on the NV4 tree, the font red aside):

| # | file:line | test | old | new |
|---|---|---|---|---|
| 1 | handlers/stria/src/nle_face.rs:2510-2512 | nletransitionface_kind_and_ease_verbs | `kind` with nothing selected at `dissolve_face()`'s playhead: refused "kind: transition is not on a cut of a video track" | the same three lines, unchanged, with the playhead past the end (no transition in reach; two lines added around them); at the old playhead `kind` now steps the dissolve at the nearest cut |

Test lines: tests/nosel.rs TABLE + kind, ease (290 -> 292, measured: the fixture has no transition in reach, `Err(Transition)`
as before), NOSEL_VERBS_ALL_KINDED 76 -> 78, `NOSEL_VERBS_ALL` deleted, the exact test replaced as above, by name
`nosel_verbs_all_nv4_kind_and_ease` (the type and the ease step on the dissolve at the V1 cut at 10 from playhead 12, one undo
step each, the cut named; none in reach: as before).
