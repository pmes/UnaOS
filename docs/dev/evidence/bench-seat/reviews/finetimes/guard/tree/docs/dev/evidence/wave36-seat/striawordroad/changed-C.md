# STRIAWORDROAD commit C (SR1347): every changed expectation, before -> after

## timeline_core (keys.rs, face.rs)
| test | before | after | why |
|---|---|---|---|
| keys ROWS_PIN (`keysdefault_rows_pin`) | Escape `(Named::Escape, 0, Faces::Host, "cancel", Some(0x1B))`; Ctrl+Return `(Named::Return, CTRL, Faces::Host, "enter", Some(0x8E))` | both `Faces::Both` | the opener and Escape rows (bench items 3, 4) |
| `keysdefault_help_counts` | `KEYSDEFAULT_RING_HELP = (93, 102)` | `(95, 103)` | +2 keyed (cancel, enter), -1 reason row (Performer::Cancel's) |
| `keyrulings_host_help_rest_unchanged` | `HELP_REST_FNV = 0x313a3a81a1e0299d` | `0x426bf81799719e20` | the six NOSEL-HELP phrases only: with them reverted and the rows flipped, the old pin passed (measured) |
| `onekeyskernel_door_is_ring_row_minus_host` (face.rs) | `ring(0x1B) == None` ("Escape is the host's cancel") | `ring(0x1B) == Some("cancel")`, and `ring(0x8E) == Some("enter")` added | the two rows |
`onekeys_ring_unreached_pin` (counts bytes, not faces): unchanged and green. `keysdefault_no_ring_reasons_are_the_fold`: unchanged and
green (the two rows are `Answer::Face` words with no performer entry: Both). `HOST_PERFORMERS` 8 -> 6 (`cancel`, `enter` out);
`Performer::Cancel` removed; `Performer::EntryLine` (Ctrl+g `enter goto`, still Host) reason: "need the entry line's paint and
the goto word, not on this face yet (the line is face::entry, 4c)" -> "need the goto word, not on this face yet (WORDROADS)".

## NOSEL-HELP: the six phrases (keys.rs HELP), before -> after
The approved wording ("the selection, or the clip under the playhead") was measured against the help's first column at
320 px (help-width.txt): five of the six would clip where the old phrase did not. Per the seat's condition 5, each was
shortened, to the wording the 37 sibling kind-3 / track phrases already use, "the clip" (with nothing selected, R136's clip
under the playhead): all six fit, each narrower than before.
| word | before | after |
|---|---|---|
| `opacity-` | selection 10 % more transparent | clip 10 % more transparent |
| `opacity+` | selection 10 % more opaque | clip 10 % more opaque |
| `clip-off` | switch the selection off / on | switch the clip off / on |
| `track-lock` | lock / unlock the selected clip's track | lock / unlock the clip's track |
| `label` | step the selection's colour label | step the clip's colour label |
| `fade-both` | clear both fades of the selection | clear both fades of the clip |

## stria (handlers/stria/tests/nle.rs, forced by the phrases)
| line | before | after |
|---|---|---|
| 20172 | `help_phrase("track-lock") == "lock / unlock the selected clip's track"` | `== "lock / unlock the clip's track"` |
| 21107 | `row.1 == "clear both fades of the selection"` | `row.1 == "clear both fades of the clip"` |

## set_clips
Host `Face::set_clips` deleted; its one caller (`clip_audio_verb`'s `audio_line`) reads `self.state.set_clips()`. The core's own
identical inline copy in `EditorState::move_here` (editor.rs) reads it too. Owed SET-CLIPS-ITER: eight more projections of the set,
each a filter_map over `set` mapping to something else (a reference, a span, a start, a length, a group, a `(track, clip)` pair):
editor.rs :1147, :7346, :9234, :11650, :15449, :16064, face/notes.rs :436, nle_face.rs :17851 (line numbers on C's tree, read with
grep before the commit); one borrowing iterator beside `set_clips` would serve them.
