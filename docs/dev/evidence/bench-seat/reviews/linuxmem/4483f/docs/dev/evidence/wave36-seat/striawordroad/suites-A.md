# STRIAWORDROAD commit A (SR1345): host suites on the commit's tree

Each run: 1-minute load < 6 and `free -m` available >= 6000 before it, one cargo at a time, CARGO_BUILD_JOBS=2.

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core` | 0 | 1741 passed, 0 failed (SR1338 recorded 1734 at the cut 6c5b1b124; +7 = `face::words::tests`) |
| `cargo test -p stria --no-fail-fast` | 101 | 1808 passed, 2 failed: `striaentryusage_bare_word_refused_with_usage` (the known container-font red at the cut) and `av1playercolour_untagged_720p_converts_bt709_by_the_size_default` (tests/media.rs:784, a 20 s wall for a decoded AV1 poster under load 7; re-run alone: 1 passed, 11.9 s) |
| `cargo test -p stria-view` | 0 | 391 passed |
| `cargo test -p nle` | 0 | 60 passed |
| `cargo check -p timeline_core --no-default-features` | 0 | go-red: a planted `std::vec::Vec` -> rc 101 (E0433), restored (gored-A.txt) |

stria: 1808 + 2 = 1810 tests against SR1338's 1807 (1806 + 1): +3 = handlers/stria/tests/wordroad.rs. No existing host test
expectation changed. After the run the table gained the 12 host census words (rows only; no host road changes: none is a
Core or transport word) and the host adapter was renamed `core_word`; re-run: `cargo test -p timeline_core --lib face::words`
7 passed, `cargo test -p stria --test wordroad` 3 passed.

## Changed host behaviour (a word that was wrongly not a word), before -> after
| typed word | before (6c5b1b124) | after |
|---|---|---|
| `stop` | `Face::verb` false: the entry line wrote `stop: not a face word` | stops at 1x (the `k` key's performer, `transport`); with nothing playing it is taken and nothing changes, nothing is written (wordroad.rs) |
| `shuttle+` / `shuttle-` | not a face word | the `l` / `j` key's shuttle step (`editor::shuttle_rate`, plays) |
| `cancel` | not a face word | the Escape key's cancel road (bin carry, find, the drag, the header hold, export / loudness / proxy / normalize); with nothing live it is taken and writes nothing (wordroad.rs asserts the message row unchanged) |
| `enter` / `enter goto` / `enter <text>` | not a face word | the entry line opens (empty / `goto ` / `<text> `), as Ctrl+Return / Ctrl+g |
| `shuttle` (bare) | not a face word | unchanged: not a face word (the road answers a transport row only at its exact word) |
No existing test pinned the old refusals (the suite above).

After the run, the host's `history_note` method and `with_redo` (reachable only from the moved `history_rows_verb`, now dead
code: rustc's never-used warning) were deleted; re-run `cargo test -p stria --no-fail-fast history`: 16 passed, 0 failed.
