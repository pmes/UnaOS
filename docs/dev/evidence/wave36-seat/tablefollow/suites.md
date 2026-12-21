# The suites, once, at 064588057 (the branch's last code commit before this one)

`cargo test --offline --locked --no-fail-fast -p <crate>` (debug, the unite run's profile), through cg.sh, one after the
other; logs/suites-064588057.txt holds each binary's result line, logs/suites-summary.txt the rc of each leg.

| crate | binaries | passed | failed | ignored | reds |
|---|---|---|---|---|---|
| demux_core | 23 | 140 | 0 | 0 | none |
| thumb_core | 7 | 25 | 0 | 1 | none |
| audio_core | 19 | 113 | 0 | 2 | none |
| gneiss_pal | 6 | 115 | 0 | 0 | none |
| nle (tools/nle) | 4 | 65 | 0 | 0 | none |
| matrix | 10 | 75 | 0 | 0 | none |
| stria | 24 | 1,874 | 2 | 10 | `striaentryusage_bare_word_refused_with_usage` (known, the container font); `nle::blocks::striaseqdirnames_tests::striaseqdirnames_lists_the_folder` (mine, below) |

`--no-run`, rc 0 each: timeline_core (16 test binaries), export_core (10), play-check (3), aether (30).
Both playerface goldens (playerface `playerface_golden_old_player`, playerface_live) passed untouched.

## The red that was mine

`striaseqdirnames_lists_the_folder` (an in-crate unit test, in the block SR1530 moved to nle/blocks.rs) walks stria's
src folder and asserted an entry named `nle.rs`; after the split the entry is the `nle` directory. It is a source scan
that names the moved file, which SR1530 said it updated in the same commit, and it was missed there (the search covered
tests/ and the gate scripts, not `#[cfg(test)]` modules in src). Fixed in the commit after 064588057: the assertion names
`nle` (one line and its doc comment); run by name: 2 passed. No other stria test changed. The remaining stria results
are the whole suite's at 064588057, whose code differs from the fix commit in that one test only.
