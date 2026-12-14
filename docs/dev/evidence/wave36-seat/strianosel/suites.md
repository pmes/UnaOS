# STRIANOSEL (SR1338) host suites, per target 'test result' lines (CARGO_BUILD_JOBS=2; each cargo gated on load < 6 and free >= 6000 MB)

## before (cut 3644fd3ee, no edit)
### tc
     Running unittests src/lib.rs
test result: ok. 832 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1768.85s
     Running tests/editlist.rs
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
     Running tests/edl.rs
test result: ok. 69 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s
     Running tests/mix.rs
test result: ok. 51 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.14s
     Running tests/ops.rs
test result: ok. 612 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.36s
     Running tests/schedule.rs
test result: ok. 45 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/seq.rs
test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/transition.rs
test result: ok. 71 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
### stria
     Running unittests src/lib.rs
test result: ok. 309 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 11.81s
     Running tests/audio.rs
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.03s
     Running tests/media.rs
test av1playercolour_untagged_720p_converts_bt709_by_the_size_default ... FAILED
test result: FAILED. 53 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 49.40s
     Running tests/nle.rs
test striaentryusage_bare_word_refused_with_usage ... FAILED
test result: FAILED. 1394 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 420.79s
     Running tests/nle_export.rs
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 25.49s
     Running tests/onekeys.rs
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
### view
     Running unittests src/main.rs
test striaperfpaintbudget_tests::striaperfpaintbudget_sixty_clips_paint ... FAILED
test result: FAILED. 390 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 28.49s
### nle
     Running unittests src/main.rs
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/cli.rs
test result: ok. 57 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 15.56s
nostd: nostd rc=0

## after (the commit's tree)
### tc lib (final run)
     Running unittests src/lib.rs
test result: ok. 836 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 853.47s
### tc integration (all files, --no-fail-fast)
     Running tests/editlist.rs
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/edl.rs
test result: ok. 69 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s
     Running tests/mix.rs
test result: ok. 51 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.07s
     Running tests/nosel.rs
test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
     Running tests/ops.rs
test result: ok. 612 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.30s
     Running tests/schedule.rs
test result: ok. 45 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
     Running tests/seq.rs
test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/transition.rs
test result: ok. 71 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
### stria
     Running unittests src/lib.rs
test result: ok. 309 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.37s
     Running tests/audio.rs
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.70s
     Running tests/media.rs
test result: ok. 54 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 29.36s
     Running tests/nle.rs
test striaentryusage_bare_word_refused_with_usage ... FAILED
test result: FAILED. 1394 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 119.28s
     Running tests/nle_export.rs
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.79s
     Running tests/onekeys.rs
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
### view
     Running unittests src/main.rs
test result: ok. 391 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 11.49s
### nle
     Running unittests src/main.rs
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/cli.rs
test result: ok. 57 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.10s
nostd: nostd rc=0
