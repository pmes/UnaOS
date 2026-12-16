# NOSEL-VERBS-ALL NV3 (SR1391): changed expectations and behaviour

What moves (MEASURE: PASS, released on the seat's word; for-peter.md): with nothing selected the 21 kind-3 words act on THE clip
under the playhead on their target tracks (lent for the one word, one undo step, nothing selected after) and the 5 track words
on its track; every one names on the note line the clip it changed (`face::notes::acted_tail`: ` on V1 clip 1`, the track and
the clip; the history entry names it too). With nothing under the playhead each refuses `NothingUnder` (NV2, Q3). Argument
forms reach the same rule through the lookup's first token (`crop 250 0 250 0`, `pip tl`): with nothing under the playhead
they fall back to their own arm, as before.

Two core functions follow the rule so both faces show one result (no face code):
- `EditorState::attrs_show_note`: with nothing selected it reads the clip the word acted on, so `attrs` shows THAT clip's
  values (measured on the host: `attrs: gain 0.0 dB, fades 0/0, opacity 100% on V1 clip 1`; without it the host showed
  `attrs on V1 clip 1`, the values lost);
- `EditorState::fill_gaps_with`: the host face calls this walk directly for its count note (not `verb`); with nothing selected
  it takes the track of the clip under the playhead (`acting_clip(Track(Either))`) and names it, so the host acts as the UnaOS
  face does (measured: `fill-gaps: 1 gap filled on V1 clip 1`; without it the host refused `no such clip`).

Three argument forms get their own row (`close-gaps all`, the `close-all` spelling; `close-gaps keep all`; `close-gaps keep
sync`: Same(WholeTimeline)): measured, without them the new `close-gaps` Track row reached them by the lookup's first token
and lent a clip to a whole-timeline word (the note named `V1 clip 1`: tests/nosel.rs per_word_table, `close-all`). The drift
gate reads them as NOSEL_FORMS (tests/nosel.rs).

Pins, old -> new: every red of the whole timeline_core and stria binaries on the NV3 tree (the font red aside), edited by
nv3pins.py (line-addressed, each old line checked, proven by its reverse; sha256 -c OK). Each keeps a nothing-selected refusal,
measured where nothing is under the playhead (two lines added around it: the playhead past the end, then put back):

| # | file:line (at the NV2 tree) | test | old | new |
|---|---|---|---|---|
| 1 | unaos/libs/media/timeline_core/src/editor.rs:2347 | striacropface_steps_and_clear_over_the_set_one_commit | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 2 | unaos/libs/media/timeline_core/src/editor.rs:2508 | striafadeset_bare_fade_skips_clips_off_the_playhead | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 3 | unaos/libs/media/timeline_core/src/editor.rs:4350 | striafreezethree_title_style_refusals | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 4 | unaos/libs/media/timeline_core/src/editor.rs:5446-5448 | striatitlestyleface_refusals | `Some(Err(EditError::NoClip)), "{w}"` | `Some(Err(EditError::NothingUnder)), "{w}"` (playhead past the end) |
| 5 | unaos/libs/media/timeline_core/src/editor.rs:5728 | striagainenvcurve_refusals | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 6 | unaos/libs/media/timeline_core/src/lib.rs:8447 | striaspeedpitchpreserve_word_is_one_commit_and_undoes | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 7 | unaos/libs/media/timeline_core/tests/ops.rs:914 | striacrop_verb_one_undo_step | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 8 | unaos/libs/media/timeline_core/tests/ops.rs:677 | striagapclose_editor_one_undo_step | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 9 | unaos/libs/media/timeline_core/tests/ops.rs:1742 | striapositionscale_words_one_undo_step_each | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 10 | unaos/libs/media/timeline_core/tests/ops.rs:2504 | striaxformpresets_words_one_undo_step_each | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 11 | unaos/libs/media/timeline_core/tests/ops.rs:2931 | striaxformmore_nudge_words_one_undo_step_each | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 12 | unaos/libs/media/timeline_core/tests/ops.rs:3497 | striagapsthree_editor_keep_one_undo_step | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 13 | unaos/libs/media/timeline_core/tests/ops.rs:3797 | striaxformkeysnav_nav_seeks_without_an_undo_step | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 14 | unaos/libs/media/timeline_core/tests/ops.rs:3917 | striaxformkeysease_ease_word_one_undo_step | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 15 | unaos/libs/media/timeline_core/tests/ops.rs:4432 | striaopacityease_word_one_commit | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 16 | unaos/libs/media/timeline_core/tests/ops.rs:4806 | striaopacityeaseface_bare_cycles | `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 17 | unaos/libs/media/timeline_core/tests/ops.rs:7261 | striamatchattrsnote_reset_refusals | `Some(Err(EditError::Reset))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 18 | unaos/libs/media/timeline_core/tests/ops.rs:8450 | striaattrsshow_note_clip_slot_refusal | `Some(Err(EditError::Attrs))` | `Some(Err(EditError::NothingUnder))` (playhead past the end) |
| 19 | unaos/libs/media/timeline_core/tests/ops.rs:8648 | striafillgapsall_refusals_change_nothing | `Err(EditError::NoClip)` | `Err(EditError::NothingUnder)` (playhead past the end) |
| 20 | unaos/libs/media/timeline_core/tests/ops.rs:8834 | striafillgapsbefore_skips_and_refuses | `Err(EditError::NoClip)` | `Err(EditError::NothingUnder)` (playhead past the end) |
| 21 | handlers/stria/tests/nle.rs:5060-5061 | striagapclose_face_words_ride_the_one_dispatch | `EditError::NoClip` | `EditError::NothingUnder` (playhead past the end) |
| 22 | handlers/stria/tests/nle.rs:5528-5529 | striacrop_face_refusal_on_the_message_row | the refusal at the old playhead | the same line, unchanged, at the playhead past the end (an argument form: its own arm) |
| 23 | handlers/stria/tests/nle.rs:7669-7670 | striapositionscale_face_pip_is_one_undo_step | `EditError::NoClip` | `EditError::NothingUnder` (playhead past the end) |
| 24 | handlers/stria/tests/nle.rs:9604-9605 | striaxformpresets_face_presets_and_placement_line | `EditError::NoClip` | `EditError::NothingUnder` (playhead past the end) |
| 25 | handlers/stria/tests/nle.rs:13398-13401 | striaxformthree_nudge_words_are_buttons | `EditError::NoClip` | `EditError::NothingUnder` (playhead past the end) |
| 26 | handlers/stria/tests/nle.rs:14155-14156 | striatitlestyleface_face_steps_and_note | `Some("title-size+: no such clip")` | `Some(format!("title-size+: {}", EditError::NothingUnder).as_str())` (playhead past the end) |
| 27 | handlers/stria/tests/nle.rs:22605-22606 | striamatchattrsnote_face_note_and_reset_button | `is_some_and(|e| e.starts_with("reset-attrs: reset-attrs:"))` | `is_some_and(|e| e == format!("reset-attrs: {}", EditError::NothingUnder))` (playhead past the end) |
| 28 | handlers/stria/tests/nle.rs:22857-22858 | striaresetattrsnote_face_note | `is_some_and(|e| e.starts_with("reset-attrs: reset-attrs:"))` | `is_some_and(|e| e == format!("reset-attrs: {}", EditError::NothingUnder))` (playhead past the end) |
| 29 | handlers/stria/tests/nle.rs:25572-25573 | striaattrsshow_face_word | `is_some_and(|e| e.starts_with("attrs: attrs:"))` | `is_some_and(|e| e == format!("attrs: {}", EditError::NothingUnder))` (playhead past the end) |
| 30 | handlers/stria/tests/nle.rs:26028-26029 | striafillgapsall_face_word | `EditError::NoClip` | `EditError::NothingUnder` (playhead past the end) |
| 31 | handlers/stria/tests/nle.rs:26752-26753 | striafillgapsbefore_face_word | `EditError::NoClip` | `EditError::NothingUnder` (playhead past the end) |
| 32 | handlers/stria/tests/nle.rs:30909-30910 | striaspeedpitchpreserve_face_pitch_word_toggles_and_undoes | `is_some_and(|e| e.ends_with("no such clip"))` | `is_some_and(|e| *e == format!("pitch: {}", EditError::NothingUnder))` (playhead past the end) |

| 33 | unaos/libs/media/timeline_core/src/editor.rs:4351 (the next line of pin 3) | striafreezethree_title_style_refusals | bare `title-style` at the old playhead: `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))`, past the end (the block's restore moved one line down) |
| 34 | unaos/libs/media/timeline_core/tests/ops.rs:8649 (the next line of pin 19) | striafillgapsall_refusals_change_nothing | `verb("fill-gaps")`: `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))`, past the end |
| 35 | unaos/libs/media/timeline_core/tests/ops.rs:8835 (the next line of pin 20) | striafillgapsbefore_skips_and_refuses | `verb("fill-gaps-before")`: `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))` at the test's own playhead (no clip under it there) |
| 36 | unaos/libs/media/timeline_core/tests/ops.rs:2505 (the next line of pin 10) | striaxformpresets_words_one_undo_step_each | `verb("scale+")`: `Some(Err(EditError::NoClip))` | `Some(Err(EditError::NothingUnder))`, past the end |

Pins 33-36 were the next lines of four tests that stopped at their first red; the second whole run measured them red
(NV3-core.log) and they were edited by line with the old text checked (each keeps `// was <old>` on the line).

Test lines added: tests/nosel.rs TABLE + 26 measured rows and the 3 forms (261 -> 290), NOSEL_VERBS_ALL 28 -> 2 (kind, ease),
NOSEL_VERBS_ALL_KINDED 50 -> 76, NOSEL_FORMS (3); by name: nosel_verbs_all_nv3_attr_names_the_clip (fade-in on A1 clip 1, the
note tail; attrs shows the lent clip's values), nosel_verbs_all_nv3_title_under_the_playhead (title-size+ on the title the
picture shows), nosel_verbs_all_nv3_track_words (close-gaps closes V1 only and names it; fill-gaps: one answer through `verb`
and through the host's direct walk).
