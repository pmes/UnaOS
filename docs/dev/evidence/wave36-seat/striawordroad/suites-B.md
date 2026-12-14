# STRIAWORDROAD commit B (SR1346): host suites on the commit's tree

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core` | 0 | 1747 passed, 0 failed (commit A 1741; +6 = `face::vocab::tests`) |
| `cargo test -p stria --no-fail-fast` | 101 | 1808 passed, 2 failed: `striaentryusage_bare_word_refused_with_usage` (the known container-font red, the same assertion at tests/nle.rs:19890) and `av1playercolour_untagged_720p_converts_bt709_by_the_size_default` (load 7.7; re-run alone: 1 passed, 11.4 s) |
| `cargo test -p stria-view` | 0 | 391 passed |
| `cargo test -p nle` | 0 | 60 passed |
| `cargo check -p timeline_core --no-default-features` | 0 | go-red: a planted `std::vec::Vec` in vocab.rs -> rc 101 (E0433), restored (gored-B.txt) |
stria's count equals commit A's (1810 tests): no host test added or lost; no host expectation changed (changed-B.md).
