# NOSEL-VERBS-ALL NV3 (SR1391): whole test binaries before the commit (R143, the seat's per-commit rule)

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --no-fail-fast` (every binary) | 0 | 1801 passed, 0 failed, 15 binaries (KEYNAMECORE's 1798 + the three by-name NV3 tests) |
| `cargo test -p stria --no-fail-fast` (every binary) | 101 | 1807 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known font red); 55 warning lines, as before |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc, 10 warnings (unchanged) |

Before the pins were edited the same binaries were red on exactly pins 1-32 of changed-NV3.md (NV3-core-red / NV3-stria-red),
then on pins 33-36 (the next lines of four of those tests); the stria run was taken after pins 1-32 and nothing the host runs
changed after it (pins 33-36 are timeline_core test lines). A throwaway probe (deleted, never committed) measured every NV3
word through both faces before the rows were final (its two findings: attrs_show_note and fill_gaps_with, changed-NV3.md).
