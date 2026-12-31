#!/bin/bash
# mstage.sh <version|hello|pm|core|vertex|builder|boot|kernel> <name> <lane options...>: one stage of the lane, the musl toolchain under ldrun; the lane's report goes to
# $S/runs/<name>.report. NOLANE=<words> puts those in the lane's place. Stops above 10 GB of target or with under 1.5 GB of memory left.
. $(dirname $0)/env.sh; s=$1; n=$2; shift 2; D=${DATE:-2026-10-26}
export HM=${HOMEDIR:-$S/lh/home/una}; export TD=$HM/target; mkdir -p $HM/w; cp $R/unaos/libs/sys/ldso_core/fixtures/rustc/*.rs $HM/w/
STD="-Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem"; L="-Clinker=rust-lld -Clinker-flavor=gnu-lld -Zunstable-options -Clink-self-contained=yes"
F=$(cat $K/kernel-features.txt); KN="$(grep '^export' $R/unaos/scripts/image-line.env | grep -v ':?' | sed 's/^export //; s/ .*//' | tr '\n' ' ') UNAOS_GIT_SHA=e7c338389"
if [ -n "$NOLANE" ]; then W1="$NOLANE"; else W1="$S/bin/una-lane run --home $HM --report $S/runs/$n.report --log $S/runs/$n.log $* --"; fi
$K/gate.sh true; t=$(date +%s.%N)
( export WRAP="$W1"; case $s in
 version) exec $K/mrun.sh $D $HM/w rustc --version;;
 hello) rm -f $HM/w/hello; exec $K/mrun.sh $D $HM/w rustc hello.rs $L;;
 pm) $K/mrun.sh $D $HM/w rustc --crate-type proc-macro pm.rs $L -L $S/t/$D/dyn && exec $K/mrun.sh $D $HM/w rustc user.rs --extern pm=libpm.so -o user $L;;
 core) exec $K/mrun.sh $D $R/unaos cargo build --offline --locked -p elf_core;;
 vertex) exec $K/mrun.sh $D $R cargo build --offline --locked -p vertex;;
 boot) EXTRA="$KN" exec $K/mrun.sh $D $R/unaos/crates/bootloader cargo build --offline --locked --release --target x86_64-unknown-uefi $STD --features unaos_ivb;;
 builder) exec $K/mrun.sh $D $R/unaos/builder cargo build --offline --locked --release;;
 kernel) EXTRA="$KN" RFL="RUSTFLAGS=-C panic=abort -C force-frame-pointers=yes" exec $K/mrun.sh $D $R/unaos/crates/kernel cargo build --offline --locked --release --target ../../x86_64-unaos.json $STD -Z json-target-spec --features $F;;
esac ) > $S/runs/$n.out 2>&1 & p=$!
while kill -0 $p 2>/dev/null; do sleep 5; if [ $(free -m | awk 'NR==2{print $7}') -lt 1500 ] || [ "$(du -sm $TD 2>/dev/null | cut -f1 | grep . || echo 0)" -gt 10000 ]; then echo "STOP: memory or disk"; for x in $(ps -eo pid,args | awk -v r="$S/bin/una-lane run" 'index($0,r)&&!/unshare|bash|env /{print $1}'); do [ "$(readlink /proc/$x/exe)" = $S/bin/una-lane ] && kill $x; done; fi; done
wait $p; echo "$s $n rc=$? s=$(echo "$(date +%s.%N)-$t"|bc | cut -c1-6) target=$(du -sm $TD 2>/dev/null | cut -f1)M"
