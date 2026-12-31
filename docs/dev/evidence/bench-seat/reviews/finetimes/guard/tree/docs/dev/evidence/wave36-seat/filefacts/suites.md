# FILEFACTS (SR1416): suites (R143, C8), host Rust only, CARGO_BUILD_JOBS=2, each cargo run behind the load wait (1- and 5-minute load under 6, MemAvailable >= 6000 MB)

| command | rc | result |
|---|---|---|
| `cargo check -p stria --tests` | 0 | the door compiles; no new warning in nle.rs |
| `cargo test -p stria --test filefacts` (by name while building, 5 runs) | 101 -> 0 | the empty WAV table refused ("wav: no samples": now one silent frame); the mono test's range held only the mono clip (now both); then 12 passed, 2 ignored |
| `cargo test -p stria --test filefacts` with the door off (go-red) | 101 | 11 of 12 red, the before sentence (gored.txt) |
| `cargo test -p stria --test filefacts -- --ignored --show-output --test-threads=1` | 0 | the two 2 h cost tests, figures in cost.md |
| `cargo test -p stria -p audio_core -p nle -p timeline_core --no-fail-fast` (once, at the commit's tree; every proxy at a dead loopback port, `CARGO_NET_OFFLINE=true`, `AUDIO_CORE_NO_ORACLE=1`) | 101 | all green but `striaentryusage_bare_word_refused_with_usage` (the known container-font red); stria nle 1394 passed 1 failed, filefacts 12 + 2 ignored, media/audio binaries green, audio_core's 15 binaries green, timeline_core 908 + 1 ignored; no `SKIP` line in the log |
