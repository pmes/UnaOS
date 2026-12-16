# STRIAEXPORT-WORDS: notes for the bench (the bench seat is shut down; these stand in for its run)

Nothing here was flown on metal. The arc is ring 3 (host) only, and its rows are `fixed-unflown`.

## Ring 3: who calls the table

Every one of these is THE table `unaos/libs/media/export_core/src/words.rs` (`export_core::words`):

| Caller | What it calls | Road |
| --- | --- | --- |
| handlers/stria/src/nle_face.rs `Face::export_verb` | `parse(args, face presets, Road::Face, picked preset)`, then `Choice::words` (the pre-run note), `ExportPlan::of` | face |
| handlers/stria/src/nle_face.rs `Face::export_marker_verb` | `parse(args, face presets, Road::Face, None)` | face |
| handlers/stria/src/nle_face.rs `export_plan_of` (the test seam) | `parse(words, PRESETS, Road::Face, None)` | face |
| handlers/stria/src/nle_face.rs `Face::choice_range` | `range_ticks` | face |
| handlers/stria/src/nle_face.rs `export_usage`, `EntryVocab::export_words` | `usage`, `completions` | face |
| handlers/stria/src/nle_face.rs `finish_export` | the job's `said` (`Choice::words`) on the result line | face |
| tools/nle/src/main.rs `export_choice` | `parse(words, PRESETS, Road::Cli, None)`, after `table_word` gathered each row word with its value | CLI |
| tools/nle/src/main.rs `export_verb` | `Choice::words` (`nle: export <words>` on stderr); `striaaacratecap_check` before any file | CLI |
| tools/nle/src/main.rs `flags`, `arg_of`, `export_usage_words`, `verb_flags` | `cli_flags`, `row`, `WORDS` | CLI |
| export_core/tests/words.rs `striaexportwords_for_peter_is_the_table` | `help_lines` (for-peter.md, generated) | both |

## K: the kernel's own parser is not ported

The kernel's export word parser (ring 0: the kernel shell's `export` verb, `shell_verb` and `apply_preset` in
unaos/crates/kernel/src/video/export.rs) is NOT ported to the table, and nothing in this arc touches it. Ring 3's export reads `export_core::words`: both the face and `nle export`. The kernel
keeps its own parser until the kernel's export retires onto export_core. Owed: STRIAEXPORT-WORDS-KERNEL, which retires
with the kernel's export.

A bench check of the kernel's export line therefore still reads the kernel's own words and defaults. A difference from
the host's table there is expected and is not a regression of this arc.

## What a bench run would check (owed, nothing flown)

- **On the face:**
  - `export <dir> crash-safe` writes a fragmented movie.mp4 / video.mp4 that plays while it is being written.
  - `export <dir> --preset web bitrate 4000` names the override on the message row before and after the run.
- **On the CLI:**
  - `nle export ... --out d` with no `--video` writes h264.
  - `--audio aac:2000` and `--mkv --audio aac` refuse with no file written.
