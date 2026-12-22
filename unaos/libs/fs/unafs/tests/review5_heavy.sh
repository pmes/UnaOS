#!/bin/sh
# UNAFSCONTRACT5 (SR10261): the heavy (release) stage of review 5's file. Arguments before a `--` go to cargo (e.g.
# `--test zz_review5_faults`); arguments after it go to the test binary (e.g. a name filter).
# UNAFSPERMIT (SR10262): no test is excluded any more (r5_notlanded_after_a_version_drop_landed holds: with no permit a
# full volume removes nothing).
echo "[review5-heavy] no test excluded"
cd "$(dirname "$0")/.." || exit 1
CARGO_ARGS=""
while [ $# -gt 0 ] && [ "$1" != "--" ]; do CARGO_ARGS="$CARGO_ARGS $1"; shift; done
[ "$1" = "--" ] && shift
# shellcheck disable=SC2086
cargo test --offline --release -p unafs --features review5-heavy $CARGO_ARGS -- --test-threads=2 "$@"
rc=$?
echo "[review5-heavy] rc=$rc"
exit $rc
