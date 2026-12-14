# STRIAWORDROAD commit C (SR1347): host suites on the commit's tree

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core` | 0 | 1749 passed, 0 failed (commit B 1747; +2 = tests/setclips.rs) |
| `cargo test -p stria --no-fail-fast` | 101 | 1809 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known container-font red, tests/nle.rs:19890) |
| `cargo test -p stria-view` | 0 | 391 passed |
| `cargo test -p nle` | 0 | 60 passed |
| `cargo check -p timeline_core --no-default-features` | 0 | go-red: a planted `std::vec::Vec` in editor.rs -> rc 101 (E0433), restored (gored-C.txt) |
stria's tests: 1810, as at commits A and B; the two phrase pins changed (changed-C.md). Targeted before the run: `cargo test -p
timeline_core --lib keys` 45 passed; `--test setclips` 2 passed.
