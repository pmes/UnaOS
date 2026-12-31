# STRIAHOSTROADS commit T (SR1356): changed expectations and behaviour

Every expectation a ruled move reaches, measured by the full suites at this tree (suites-T.md). Three host test lines and one
core line pinned a nothing-selected refusal at a playhead where the ruled word now acts; each keeps its refusal, byte-identical,
measured where the word still refuses (no clip under the playhead / no cut in reach), and the playhead is put back after. For those four no
assert line, string or count was edited: lines were only added. The fifth row is E's, edited (one value moved lists).

| test (file:line at the cut) | before | after |
|---|---|---|
| handlers/stria/tests/nle.rs `striaaudiocrossfade_face_refusal_on_the_message_line` | `xfade` at playhead 0, nothing selected -> "xfade: no clip selected (select the incoming audio clip)" | the same line, measured at `timeline.end() + 10` (no cut in reach); at 0 the word now crossfades the cut at 10 (NOSEL-TRANSITION) |
| handlers/stria/tests/nle.rs `striaclipspeed_face_speed_word_halves_the_drawn_width_and_undo_restores` | `speed` at 0, nothing selected -> "speed: no such clip" | the same line at `timeline.end() + 10` (no clip under the playhead); at 0 it now acts on the clip under the playhead (kind 3, ruling A) |
| handlers/stria/tests/nle.rs `striaclipspeedthree_face_rspeed_button_cycles_with_a_ripple` | `rspeed` at 0, nothing selected -> "rspeed: no such clip", undo depth 0 | the same lines at `timeline.end() + 10`; at 0 it now ripples the clip under the playhead (kind 3, ruling A) |
| unaos/libs/media/timeline_core/tests/transition.rs `striakslip_slipslide_word_maps_the_words` (COMMIT E's move, SR1354; red since 64947026d, found by this full run: E's by-name runs covered the lib's kslip KATs, not this file) | `slipslide_word("nudge+") == None` | `Some("nudge 1")` (E moved the host face's nudge± / roll±10 rewrite into the core, ruling Q2's step rows); `"nudgex"` takes its place in the refused list |
| unaos/libs/media/timeline_core/tests/ops.rs `striaaudiocrossfade_refusals_by_name` | `xfade` at 0, nothing selected -> `Err(NoClip)` | the same check at playhead 45 (the gap: edits 40 and 50, neither a cut); at 0 the cut at 20 is in reach |

Measured red first: the full suites at this tree before these lines went red on exactly these four (logs T-core.txt ops.rs:445,
T-stria.txt nle.rs:4851 / 4430 / 13083), plus the known font red; green by name after (T-fix-core.txt, T-fix-stria.txt).

Core test lines:
- tests/nosel.rs: TABLE + the nine NOSEL-VERBS rows (202 -> 211), measured on its fixture (speed / rspeed `Ok`, act on V1 clip 1;
  title `Ok`, Same; the four spellings of Need forms `Err(NoClip)`; close-sync / close-all `Ok`); the coverage test reads ROWS'
  Editor words plus NOSEL_VERBS; `acted_on` names `Acted::Edit`; new: the exact owed list NOSEL_VERBS_ALL (78), the reach, the
  tie, dur.
- src/editor.rs strianosel_with_a_selection_every_word_is_its_arm: a spelling row's reference arm is its form's
  (`verb_unnamed(spelled(w))`), since `verb` spells first.
- tests/edits.rs edits_speed_and_title_in_the_dispatch (this arc's own test, from E): `speed` with nothing selected now acts on the clip the picture shows
  (kind 3, ruling A); was `Err(NoClip)`.

Behaviour that moves (the seat's rulings):
- NOSEL-TRANSITION: with nothing selected (and no transition selected), `dur-` / `dur+` / `xfade` / `xfade-curve` act on the edit
  at or beside the playhead on the target tracks (`EditorState::acting_cut`: the two edits bounding the playhead per track, the
  earlier on a tie, the higher track on the same tick, locked tracks passed over); nothing selected after; one undo step named
  `<word> (V1 cut at <tc>)`; the note's tail ` on V1 cut at <tc>`. With no edit in reach the word runs its arm as before (the same
  refusal: `xfade` NoClip, `dur` Transition).
- NOSEL-VERBS: `speed` / `rspeed` with nothing selected act on the clip under the playhead (kind 3 either); `title` and the six
  spellings' rows change nothing (title is Same; a spelling resolves to its form before the kind is read).
- The 78 other Editor words: unchanged (nosel-verbs-all.md).
