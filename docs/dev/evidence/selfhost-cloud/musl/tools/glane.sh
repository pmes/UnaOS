#!/bin/bash
# glane.sh <home> <dir> <lane options> -- <cmd>: the glibc toolchain under the lane, host programs linked by hostld (../../tools/lane)
. $(dirname $0)/env.sh; H=$1; d=$2; shift 2; L=$S/bin/hostld; mkdir -p $H/tmp $H/.cargo
[ -x $L ] || cc -O1 -DRL="\"$TC/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld\"" $E/tools/lane/hostld.c -o $L
cat > $H/.cargo/config.toml <<C
$(cat $S/vend.cfg 2>/dev/null)
[host]
linker = "$L"
rustflags = ["-Clinker-flavor=gnu-lld", "-Zunstable-options"]
[target.x86_64-unknown-linux-gnu]
linker = "$L"
rustflags = ["-Clinker-flavor=gnu-lld", "-Zunstable-options"]
C
$K/devok.sh "before $*" || exit 99
cd "$d"; env -i PATH=/usr/bin:/bin HOME=$H CARGO_HOME=$H/.cargo CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=${TD:-$H/target} TMPDIR=$H/tmp LANG=C \
  CARGO_UNSTABLE_HOST_CONFIG=true CARGO_UNSTABLE_TARGET_APPLIES_TO_HOST=true CARGO_TARGET_APPLIES_TO_HOST=false ${EXTRA:-} \
  $K/sealed.sh /usr/bin/env -u SEALED PATH=$TC/bin $S/bin/una-lane run --home $H "$@"
r=$?; $K/devok.sh "after $*" && exit $r
