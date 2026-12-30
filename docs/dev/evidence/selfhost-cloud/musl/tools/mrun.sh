#!/bin/bash
# mrun.sh <date> <dir> <cmd...>: one sealed run with the musl toolchain alone on PATH; WRAP goes in front (strace, the lane). E.g.
#   mrun.sh 2026-10-26 /some/dir rustc --version
. $(dirname $0)/env.sh; D=$1; d=$2; shift 2; T=$S/t/$D; H=${HM:-$S/h/$D}; LL=$T/sys/lib/rustlib/$TRI/bin/rust-lld; mkdir -p $H/.cargo $H/tmp
FL='"-Clinker-flavor=gnu-lld", "-Zunstable-options", "-Clink-self-contained=yes", "-L'$T/dyn'"'
cat > $H/.cargo/config.toml <<C
$(cat $S/vend.cfg 2>/dev/null)
[host]
linker = "$LL"
rustflags = [$FL]
[target.$TRI]
linker = "$LL"
rustflags = [$FL]
C
$K/devok.sh "before $*" || exit 99
cd "$d"; env -i PATH=/usr/bin:/bin HOME=$H CARGO_HOME=$H/.cargo CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=${JOBS:-1} CARGO_TARGET_DIR=${TD:-$H/target} TMPDIR=$H/tmp LANG=C \
  CARGO_UNSTABLE_HOST_CONFIG=true CARGO_UNSTABLE_TARGET_APPLIES_TO_HOST=true CARGO_TARGET_APPLIES_TO_HOST=false ${EXTRA:-} "${RFL:-NONE=1}" \
  $K/sealed.sh /usr/bin/env -u SEALED -u NONE PATH=$T/sys/bin ${WRAP:-} "$@"
r=$?; $K/devok.sh "after $*" && exit $r
