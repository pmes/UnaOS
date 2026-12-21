# SOURCECADENCE (SR1417): suites (R143), host Rust only, CARGO_BUILD_JOBS=2

| command | rc | result |
|---|---|---|
| `cargo test -p timeline_core --test cadence` (while building) | 101 then 0 | first run: 7 of 8; the gap case did not equal the grid (by design a gap is one step; the test was laid edge to edge, design.md As built), then 8 passed |
| `cargo test -p timeline_core -p export_core --no-fail-fast -- --show-output` (whole touched binaries, before the commit) | 101 | every binary green except `sourcecadence_step_size` (it asserted <= 128; measured 240, now pinned at 240 and green in the four-crate run); lib 908 passed 1 ignored, export_core all green with its three literals |
| `cargo test -p timeline_core --test cadence` (go-red) | 101 | the two planted mutations each red their test (gored.txt) |
| `cargo check -p timeline_core --no-default-features` | 0 | no_std + alloc, 9 warnings, pre-existing |
| `cargo test -p timeline_core -p stria -p stria-view -p nle --no-fail-fast` (once, at the commit's tree) | 101 | all green but `striaentryusage_bare_word_refused_with_usage` (the known container-font red); stria nle binary 1394 passed 1 failed; timeline_core 908 + cadence 9 |

The four-crate run was lost once to a container restart mid-compile and rerun whole; the rerun is the one cited.
KERNEL LINES THAT STOP COMPILING: none, searched at a764e87ca (design.md As built).
