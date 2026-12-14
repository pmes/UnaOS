# STRIAHOSTROADS commit C (SR1352): host suites on the commit's tree

Baseline (the cut 672feab4d is code-identical to SR1347's 0417aade0: `git diff --stat` names only two evidence files):
SR1347's suites-C.md — timeline_core 1749; stria 1809 + 1 known red; stria-view 391; nle 60.
Each run gated on 1-min load < 6 and MemAvailable >= 6000 MB, one at a time, CARGO_BUILD_JOBS=2, the warm target dir.

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core` | 0 | 1752 passed, 0 failed (1749 + tests/cancel.rs 3) |
| `cargo test -p stria --no-fail-fast` | 101 | 1809 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known container-font red, not this arc's) |
| `cargo test -p stria-view` | 0 | 391 passed |
| `cargo test -p nle` | 0 | 60 passed |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc; go-red: a planted `std::vec::Vec` fn in face/words.rs -> rc 101 (E0433), restored |
Targeted first: `cargo test -p timeline_core --test cancel` 3 passed; go-red in gored-C.txt.
`av1playercolour_untagged_720p_converts_bt709_by_the_size_default` passed in this run (load 3.4 at the stria start).

After the suites, the host's `bin_carry_cancel` wrapper (no caller left: rustc's dead-code warning) and its emptied `impl Face {}`
block were deleted; on that final tree: `cargo test -p stria --test wordroad` rc 0, 3 passed; `cargo test -p stria
--no-fail-fast` rc 101, 1809 passed, 1 failed (the same known font red).
