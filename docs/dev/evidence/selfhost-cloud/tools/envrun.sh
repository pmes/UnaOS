#!/bin/bash
# envrun.sh <cmd...>: a clean environment, the pinned toolchain's own bin first (no rustup shim).
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf
TC=/root/.rustup/toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu
exec env -i PATH=$TC/bin:/usr/bin:/bin HOME=$S/home CARGO_HOME=${CH:-/root/.cargo} CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 \
 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 CARGO_TARGET_DIR=${TD:?} TMPDIR=$S/tmp LANG=C ${EXTRA:-} "$@"
