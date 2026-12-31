# STRIAEXPORT-WORDS: the F4 pin list (the tests that move when "last written wins" replaces the face's preset refusals)

Read at b7a4406a2; to be re-checked at the joined base before SR1419. Reason, for every row: the coordinator's F4 decision.
A preset is a starting point, and a word written after it changes that one value. The face states the effective choice
on its result line and its pre-run line, and names an override once ("preset web, with bitrate 4000 in place of its
crf").

Two face rules reverse:
- **SR10233 (keeper):** a rate or plan word beside a preset in force was refused, in the form
  `<w> cannot go with --preset <p>: ...` or `<w> cannot go with the picked preset <p>: ...`.
- **SR871 / SR9856:** `--preset <p>` beside a format or audio word was refused as `--preset <p> takes only [<dir>]`.

Each entry below gives the test, where it lives, the old pin, and the new one.

- **`keeperpresetplan_refused_by_the_word_typed`** (handlers/stria/src/nle_face.rs:21146)
  - Old: `preset_plan_refusal` refuses every `EXPORT_PLAN_KEYS` word and `two-pass` beside `--preset web` and beside
    the picked web / proxy (13 assertions).
  - New: the function is deleted. The test becomes an export_core `words` test: each word after `--preset web` sets
    its value over the preset's, and `Choice::words()` names the override.
- **`keeperfix_picked_preset_one_rule`** (nle_face.rs:21167)
  - Old: `picked_preset_in_force` says whether the picked preset applies to `export`, `export <dir>` or `export aq`.
  - New: the rule stays (when a picked preset applies is unchanged); it moves into `words` as the picked preset's row.
    Its assertions keep their inputs. The words then override instead of refusing.
- **`keeperpresetplan_face_refuses_and_starts_nothing`** (nle_face.rs:21181)
  - Old: `export: scenecut cannot go with --preset web: ...` and `export: aq cannot go with the picked preset web: ...`,
    with no job started.
  - New: the job starts with web's values and scenecut / aq as written. The pre-run line names the override:
    `preset web, with scenecut 40 in place of its scenecut` (the wording comes from the table, pinned at build).
- **`keeperfix_picked_preset_plan_words_follow_the_preset_rule`** (handlers/stria/tests/nle.rs:36499)
  - Old: `export: aq cannot go with the picked preset web: the preset sets the H.264 options (pick preset none to use aq)`.
  - New: `export aq` under the picked web exports with aq overriding web's aq, and the line names it.
- **`striaexportloneaudio_preset_keeps_lone_audio`** (nle.rs:33391)
  - Old: `export {aac|none|png|h264} --preset web` gives `export: --preset web takes only [<dir>]`, with no job.
  - New: the preset written after the word wins for that value (`export aac --preset web` is web whole), and the line
    says web. The test's first half (a picked preset keeps a lone audio word) is unchanged.
- **`striaexportpresets_refused_by_name`** (nle.rs:5196), its row at :5204
  - Old: `export <d> png --preset web` gives `export: --preset web takes only [<dir>]`.
  - New: that row leaves the refused list, and it exports web (the preset written last). The test's other rows
    (`--preset` with no name, an unknown preset) are unchanged.

Unchanged and consistent with last-wins, so they stay:
- `striaexportpresetsmore_explicit_words_win`: explicit words beat the PICKED preset;
- `striaexportpresetsmore_bare_export_takes_the_pick`;
- the CLI's `cli_export_preset_bitrate_overrides_its_crf` and `striaexportpresetsnext_cli_preset_scale_then_knob_wins`
  (SR948 and SR989, last wins already).

## Accepted, with one sharpening for (5) and (6) (coordinator)
Both orders are pinned. The pre-run line and the result line say what happened to the other word:
- **`export png --preset web`:** web whole, because the preset came last. The line reads
  `preset web (it replaces png, written before it)`.
- **`export --preset web png`:** web with png in place of its picture. The line names it the same way, as
  `preset web, with png in place of its h264`. The exact text is the table's override template, pinned at build next
  to the first.
- The same two forms apply for an audio word (`aac` / `none`) and for a rate word (`bitrate 4000` after web gives
  "with bitrate 4000 in place of its crf").
