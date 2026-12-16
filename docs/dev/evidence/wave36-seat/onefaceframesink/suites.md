# ONEFACE-FRAMESINK step 1 (SR1415): the runs at this commit's tree (R143: the whole stria binaries once)

| command | rc | counts |
|---|---|---|
| `cargo test -p stria --no-fail-fast` | 101 | 1809 passed, 1 failed: `striaentryusage_bare_word_refused_with_usage` (the known font red); 55 warning lines, as at the base |
| `cargo test -p stria --no-fail-fast --test media --test audio` (while building, before the new test) | 0 | media 54, audio 7: every Player pin unchanged |
| `cargo test -p stria --test media oneface_framesink` | 0 | 1 passed (the new test) |
| `cargo test -p play-check -p aethervideo-check -p aether-shell --no-run` | 0 | built; aether-shell and aethervideo-check with no line changed |
| `cargo test -p play-check --bin play-check` | 0 | 8 passed (its unit tests, unchanged) |
| `cargo test -p play-check --test audio_oracle` | 101 | bear-opus.webm SNR -0.06 dB: identical at the base c2ea43e05 (preexisting-red.md), not this change's |

A note on one run: `cargo test -p play-check --bin play-check` alone first failed to compile against the OLD Player trait. It
resolves stria with its own feature set, and that unit had last been built by the base-worktree comparison run in the same
shared target directory (cargo took it as fresh). Touching the changed sources rebuilt it from this tree: 8 passed.
