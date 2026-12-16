# MP3-FAST: suites (C8), host Rust only, CARGO_BUILD_JOBS=2, each cargo run behind the load wait (1- and 5-minute load under 6, MemAvailable >= 6000 MB)

| at | command | rc | result |
|---|---|---|---|
| building | `cargo check -p audio_core --no-default-features` | 0 | no_std, no warning |
| building | `cargo test -p audio_core --test mp3_fast -- --show-output` | 0 | 4 passed first run (pre-roll table, lengths: design.md) |
| building | the three go-reds | 101 | gored.txt |
| building | `cargo test -p stria --test filefacts --test media --test audio` | 0 | 12 + 55 + 7 |
| once | the 2 h cost tests (audio_core and stria, `--ignored`) | 0 | cost.md |
| SR1439's own tree | no_std check; `mp3_fast`; stria filefacts, media, audio | 0 | 3 (the seek test is SR1440's), 12, 55, 7 |
| SR1440's tree | `cargo test -p audio_core --test seek_kat --test mp3_fast` | 0 | 8 (TEST.MP3 not staged: testf_mp3 skips) + 4 |
| SR1441, once | `cargo check -p audio_core --no-default-features` | 0 | no_std |
| SR1441, once | `cargo test -p audio_core -p stria -p nle -p timeline_core --no-fail-fast` (every proxy at a dead loopback port, `CARGO_NET_OFFLINE=true`, `AUDIO_CORE_NO_ORACLE=1`) | 101 | all green but `striaentryusage_bare_word_refused_with_usage` (the known container-font red): stria nle 1394 + 1 failed, filefacts 12, media 55, audio 7; audio_core mp3_fast 4 (+1 ignored), seek_kat 8, every other audio_core binary green; timeline_core 908 + 1 ignored |
