#!/bin/bash
# lane.sh <name> <dir> <lane options...> -- <cmd...> : one run under the lane, sealed, in the empty environment of a UnaOS session
S=/root/unaos-bench/scratch/cloud/wave36/lanebench; n=$1; d=$2; shift 2
H=$S/w/home/una; TC=/root/.rustup/toolchains/nightly-2026-10-26-x86_64-unknown-linux-gnu; RL=$TC/lib/rustlib/x86_64-unknown-linux-gnu/bin/rust-lld
G=/usr/lib/x86_64-linux-gnu; GG=/usr/lib/gcc/x86_64-linux-gnu/13
mkdir -p $H/tmp $H/.cargo $S/runs
cat > $H/.cargo/config.toml <<C
$(cat $S/vend.cfg)
[host]
linker = "$S/hostld"
rustflags = ["-Clinker-flavor=gnu-lld", "-Zunstable-options"]
[target.x86_64-unknown-linux-gnu]
linker = "$S/hostld"
rustflags = ["-Clinker-flavor=gnu-lld", "-Zunstable-options"]
C
while [ "$(df -Pm / | awk 'NR==2{print $4}')" -lt 5000 ]; do echo "no disk"; sleep 30; done
cd "$d"; exec env -i PATH=/usr/bin:/bin HOME=$H CARGO_HOME=$H/.cargo CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1 CARGO_TARGET_DIR=${TD:-$H/target} TMPDIR=$H/tmp LANG=C \
  CARGO_UNSTABLE_HOST_CONFIG=true CARGO_UNSTABLE_TARGET_APPLIES_TO_HOST=true CARGO_TARGET_APPLIES_TO_HOST=false "RUSTFLAGS=-C panic=abort -C force-frame-pointers=yes" ${EXTRA:-} \
  $S/sealed.sh /usr/bin/env -u SEALED PATH=$TC/bin $S/una-lane run ${LAYER---set stamps-ns --linuxabi $S/benche/unaos/crates/kernel/src/arch/x86_64/linuxabi --hand /home/user/exec/lanebench/tools/una-lane/hand-bench.tsv} --home $H --report $S/runs/$n.report --log $S/runs/$n.log "$@" > $S/runs/$n.out 2>&1
