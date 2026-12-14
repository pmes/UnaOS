# STRIAHOSTROADS commit T (SR1356): the full host suites, once, at the arc's last commit (R143)

Each run went through the gated runner (1-min load < 6 and MemAvailable >= 6000 MB, one at a time, CARGO_BUILD_JOBS=2, the
warm target dir); `cmd > log 2>&1; echo rc=$?`. The logs are copied verbatim into logs-T/, as .txt: ledger-check reads every *.log under evidence as a serial excerpt and asks it for a boot anchor (measured: 12 findings as .log, 0 as .txt).

The record, on the tree this commit carries:

| command | rc | counts | log |
|---|---|---|---|
| `cargo test -p timeline_core --no-fail-fast` | 0 | 1775 passed, 0 failed (15 binaries: lib, 13 test files, doc-tests) | logs-T/T3-core.txt |
| `cargo test -p stria --no-fail-fast` | 101 | 1809 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known container-font red, not this arc's); `av1playercolour_untagged_720p_converts_bt709_by_the_size_default` passed | logs-T/T2-stria.txt |
| `cargo test -p stria-view` | 0 | 391 passed | logs-T/T-view.txt |
| `cargo test -p nle` | 0 | 60 passed | logs-T/T-nle.txt |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc; 10 warnings, the same 10 as at E / N / P | logs-T/T-nostd.txt |

How the record was reached (nothing hidden):
1. The first full run (T-core.txt, T-stria.txt; view, nle, no_std as above) went red on four nothing-selected refusal pins the
   ruled moves reach: tests/ops.rs:445 (`xfade`), handlers/stria/tests/nle.rs:4851 (`xfade`), :4430 (`speed`), :13083
   (`rspeed`). `cargo test -p timeline_core` without `--no-fail-fast` stopped at tests/ops.rs, so 1613 + 1 is a partial count.
2. Each was re-measured where the word still refuses (changed-T.md); green by name (T-fix-core.txt 1 passed, T-fix-stria.txt
   3 passed).
3. The second run (T2-core.txt, T2-stria.txt): stria as in the table; core went red on tests/transition.rs:1009
   `striakslip_slipslide_word_maps_the_words`, a pin commit E (SR1354) moved (`nudge+` now maps) and E's by-name runs did not
   reach. That pin is updated here (changed-T.md, fifth row).
4. The third core run (T3-core.txt, with `--no-fail-fast` so every binary runs) is the record above.

Counts against the cut (SR1347's suites, the cut code-identical): timeline_core 1749 -> 1775 (+3 cancel, +5 says, +7 edits,
+7 picks, +4 nosel); stria 1809 + 1 known red, unchanged in number; stria-view 391; nle 60.
