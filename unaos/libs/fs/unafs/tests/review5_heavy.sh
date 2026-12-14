#!/bin/sh
# UNAFSCONTRACT5 (SR10261): the heavy (release) stage of review 5's UNEDITED file. The by-name exclusion is printed on
# every run, never a silent skip. Arguments before a `--` go to cargo (e.g. `--test zz_review5_faults`); arguments after
# it go to the test binary (e.g. a name filter).
EXCLUDED=r5_notlanded_after_a_version_drop_landed
echo "[review5-heavy] EXCLUDED BY NAME: $EXCLUDED"
echo "[review5-heavy] reason: it asserts the kept-version count is unchanged after a NotLanded save; the scene leaves 4 free"
echo "[review5-heavy]   blocks for a save that needs 6, so the room drop must LAND before the save spends its room (K8a)."
echo "[review5-heavy]   Seat ruling R-1 accepts it: the answer tells the count (CommitStats::versions_dropped), asserted by"
echo "[review5-heavy]   bench5_notlanded_after_a_version_drop_tells_the_count (tests/zz_review5_bench.rs, not gated)."
cd "$(dirname "$0")/.." || exit 1
CARGO_ARGS=""
while [ $# -gt 0 ] && [ "$1" != "--" ]; do CARGO_ARGS="$CARGO_ARGS $1"; shift; done
[ "$1" = "--" ] && shift
# shellcheck disable=SC2086
cargo test --offline --release -p unafs --features review5-heavy $CARGO_ARGS -- --test-threads=2 --skip "$EXCLUDED" "$@"
rc=$?
echo "[review5-heavy] rc=$rc (one test excluded by name: $EXCLUDED)"
exit $rc
