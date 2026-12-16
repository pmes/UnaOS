# STRIAKEYSDEFAULT (SR1312) host suites: per-target 'test result' lines (CARGO_BUILD_JOBS=2, --no-fail-fast for stria)

## before (cut 30b243bcb, before any edit)
### cargo test -p timeline_core
     Running unittests src/lib.rs 
test result: ok. 788 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 756.10s
     Running tests/editlist.rs 
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/edl.rs 
test result: ok. 69 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/mix.rs 
test result: ok. 51 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.04s
     Running tests/ops.rs 
test result: ok. 612 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.09s
     Running tests/schedule.rs 
test result: ok. 45 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/seq.rs 
test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/transition.rs 
test result: ok. 71 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
### cargo test -p stria --no-fail-fast
     Running unittests src/lib.rs 
test result: ok. 308 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.00s
     Running tests/audio.rs 
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.53s
     Running tests/media.rs 
test result: ok. 54 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.36s
     Running tests/nle.rs 
test result: FAILED. 1393 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 68.45s
     Running tests/nle_export.rs 
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.58s
     Running tests/onekeys.rs 
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test striaentryusage_bare_word_refused_with_usage ... FAILED
### cargo test -p stria-view
     Running unittests src/main.rs 
test result: ok. 391 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.11s
### cargo test -p nle
     Running unittests src/main.rs 
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/cli.rs 
test result: ok. 57 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.64s

## final (the commit tree)
### cargo test -p timeline_core
     Running unittests src/lib.rs 
test result: ok. 792 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 713.04s
     Running tests/editlist.rs 
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/edl.rs 
test result: ok. 69 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/mix.rs 
test result: ok. 51 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s
     Running tests/ops.rs 
test result: ok. 612 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.09s
     Running tests/schedule.rs 
test result: ok. 45 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/seq.rs 
test result: ok. 31 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/transition.rs 
test result: ok. 71 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
### cargo test -p stria --no-fail-fast
     Running unittests src/lib.rs 
test result: ok. 309 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.02s
     Running tests/audio.rs 
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.53s
     Running tests/media.rs 
test result: ok. 54 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.63s
     Running tests/nle.rs 
test result: FAILED. 1394 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 72.98s
     Running tests/nle_export.rs 
test result: ok. 41 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 4.92s
     Running tests/onekeys.rs 
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test striaentryusage_bare_word_refused_with_usage ... FAILED
### cargo test -p stria-view
     Running unittests src/main.rs 
test result: ok. 391 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 6.96s
### cargo test -p nle
     Running unittests src/main.rs 
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/cli.rs 
test result: ok. 57 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 2.97s
