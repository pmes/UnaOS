# NOSEL-VERBS-ALL NV4 (SR1392): the full four-crate run, once, at the arc's last commit (R143); logs in logs-NV4/ (as .txt)

| command | rc | counts |
|---|---|---|
| `cargo test -p timeline_core --no-fail-fast` | 0 | 1802 passed, 0 failed, 15 binaries |
| `cargo test -p stria --no-fail-fast` | 101 | 1807 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known font red); 55 warning lines, as before |
| `cargo test -p stria-view` | 0 | 391 passed |
| `cargo test -p nle` | 0 | 60 passed |
| `cargo test -p keyname_core` | 0 | 1 passed |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc, 10 warnings (unchanged) |
| `cargo check -p keyname_core` | 0 | 0 warnings |

Before it: the whole timeline_core (1802, 0 failed) and stria binaries measured the one pin of changed-NV4.md red, then green
by name (`nletransitionface_kind_and_ease_verbs`, 1 passed).
