#!/bin/bash
# stage.sh <hello|core|boot|builder|kernel> <name> <lane options...>
S=/root/unaos-bench/scratch/cloud/wave36/lanebench; R=/home/user/exec/lanebench; s=$1; n=$2; shift 2
STD="-Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem"
F=$(awk -F= '/^arg=witness/{print $2}' $S/rec/lines.txt)
KN="$(grep '^export' $R/unaos/scripts/image-line.env | grep -v ':?' | sed 's/^export //; s/ .*//' | tr '\n' ' ') UNAOS_GIT_SHA=671d52ace"
t=$(date +%s.%N)
case $s in
 hello) $S/hello.sh $n "$@";;
 core) $S/lane.sh $n $R/unaos "$@" -- cargo build --offline --locked -p elf_core;;
 boot) EXTRA="$KN" $S/lane.sh $n $R/unaos/crates/bootloader "$@" -- cargo build --offline --locked --release --target x86_64-unknown-uefi $STD --features unaos_ivb;;
 builder) $S/lane.sh $n $R/unaos/builder "$@" -- cargo build --offline --locked --release;;
 kernel) EXTRA="$KN" RF=1 $S/lanek.sh $n $R/unaos/crates/kernel "$@" -- cargo build --offline --locked --release --target ../../x86_64-unaos.json $STD -Z json-target-spec --features $F;;
esac
echo "$s $n rc=$? s=$(echo "$(date +%s.%N)-$t0$t"|bc | cut -c1-8) target=$(du -sm $S/w/home/una/target 2>/dev/null | cut -f1)M"
