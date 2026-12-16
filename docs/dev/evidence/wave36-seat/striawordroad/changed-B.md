# STRIAWORDROAD commit B (SR1346): what moved, and every call site and expectation that changed

Moved whole from handlers/stria/src/nle_face.rs into unaos/libs/media/timeline_core/src/face/vocab.rs: `ArgKind`, `WordList`
(`words` now takes the face's facts for its Export list), `ENTRY_ARGS`, `arg_kind`, `arg_values`, `arg_matches`,
`AAC_RATE_RULE`, `aac_rate_hint`, `TC_OFF`, `tc_units`, the `tc` usage, `ENTRY_USAGE` (still `(word, fn)` rows: the fn now
takes the face's facts), `entry_usage`, `IN_USAGE`, `OUT_USAGE`. The host re-exports the six consts / fns other code reads
(`pub use timeline_core::face::vocab::{tc_units, AAC_RATE_RULE, ENTRY_USAGE, IN_USAGE, OUT_USAGE, TC_OFF}`).

`EntryFacts` (timeline_core face/entry.rs) is now the face's PLATFORM facts only: `export_words`, `aac_rates`,
`default_aac_kbps`, `export_usage`, `offer` (all defaulted: a face with no exporter, `NoVocab`). Removed: `args`, `usage`,
`arg_hint` (their bodies are the core's vocabulary). The kernel names neither the trait nor those methods (kernel-census.txt):
it passes `NoVocab`, unchanged.

Host: `EntryVocab` implements the five facts from `VIDEO_NAMES`, `nle_export::AUDIO_NAMES`, `EXPORT_ALL`,
`aac_rate_words`, `nle_export::DEFAULT_AAC_KBPS`, `export_usage` and the Seq File offer. ONE usage adapter `face_usage`
(the fn pointer `notes::refusal_usage` takes, and `usage_refusal`, `usage_tail`, the argument tail). Test doors
`values_at` / `matches_at` / `rate_hint_at` (cfg(test)) over the core fns with this face's facts.

## Call sites renamed (38 lines; expectations byte-identical)
| old name | new name | lines (nle_face.rs after B) |
|---|---|---|
| `arg_values(&tl, verb, k)` | `values_at(&tl, verb, k)` | striaentryargs_table_and_word 12421-12426, striaentrywords_rows_read_the_parsers_lists 12798-12809, striaentryargaacrate_rates_and_rule 20924, striaentryargtrack_rows_read_track_label 20953-20959 (18 calls) |
| `arg_matches(&tl, verb, k, prefix)` | `matches_at(...)` | striaentryargaacrate_rates_and_rule 20915-20924 (8 calls) |
| `aac_rate_hint(verb, k, prefix)` | `rate_hint_at(...)` | striaentryargaacrate_rates_and_rule (3 calls) |
| `entry_usage(word)` / the fn pointer | `face_usage` | `usage_tail` 13916, `usage_refusal` 13931, `refusal_usage` (fn pointer), the argument tail 20183, striaentryusage_refusals_and_rows 13973, striaentryusagekernel_one_table 14322-14325 |
`striaentryargtrack_tests` gained `use timeline_core::face::notes::track_labels;` (the host's file-level import of it was
only for the moved `arg_values`).

## Core test expectation changed (1)
`timeline_core::face::entry::tests::faceentry_arg_complete_and_hint`: its test face supplied the vocabulary (`args`: reels A /
AB / B; `usage`: `goto <tc>`). The vocabulary is the core's now, so the test reads the reels from a timeline holding A, AB, B
(same `2: A AB` hint and the same Tab cycle) and the goto hint is the core's usage line:
before `Some("goto <tc>")` -> after `Some("goto <timecode|frames>")` (the host's text since STRIAENTRYHINT SR9193). The offer
line is unchanged. `faceentry_default_facts` (NoVocab) is unchanged and passes.

## Transcribed KATs (face::vocab::tests, names kept)
striaentryargs_table_and_word, striaentrywords_rows_read_the_parsers_lists (the export lines over a test exporter),
striaentryargtrack_rows_read_track_label, striaentryargaacrate_rates_and_rule (over the test exporter; plus: no exporter, no
rate hint), striaentryusagekernel_one_table (plus: no exporter, no export usage), and vocab_novocab_core_vocabulary (the kernel's
face: `size ` -> `2: A B`, `tc f` -> `1: frames`, `mute ` -> `2: V1 A1`, `goto 12` -> its usage, `mark ` -> `3: in out clear`).
The host's own entry tests still run against the host face (the oracle): `cargo test -p stria striaentry` 19 passed, 1 red (the
known font test, the same assertion at tests/nle.rs:19890 as at commit A).
