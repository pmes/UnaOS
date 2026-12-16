# NOSEL-VERBS-ALL NV1 (SR1389): whole test binaries before the commit (R143, the seat's per-commit rule)

Base 7ea612033 (the joined Stria line; the seat's run of that tree: 4052 passed, 1 failed, the font red). Gated runner, one at
a time, CARGO_BUILD_JOBS=2.

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --no-fail-fast` (every binary: the lib, which holds editor.rs, and all 13 test files) | 0 | 1794 passed, 0 failed, 15 binaries |
| `cargo test -p stria --no-fail-fast` (every binary: `refusal_note` reaches the host's notes) | 101 | 1807 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known font red) |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc, 10 warnings (unchanged) |
| `cargo test -p timeline_core --no-fail-fast --test nosel` (while building) | 0 | 14 passed |

1794 + 1807 + stria-view 391 + nle 60 (untouched crates, not rerun) = 4052 passed: the seat's count of the joined tree, so nothing moved.
