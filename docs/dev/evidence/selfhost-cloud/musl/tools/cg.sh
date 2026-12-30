#!/bin/bash
# cg.sh <cargo arguments>: the tree's own cargo, gated and sealed
. $(dirname $0)/env.sh; cd $R; $K/devok.sh before || exit 99
export CARGO_TARGET_DIR=$W/tgt-selfmusl CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=2 TMPDIR=$W/tmp CARGO_NET_OFFLINE=true
$K/gate.sh timeout 3000 $K/sealed.sh cargo "$@"; r=$?; $K/devok.sh after && exit $r
