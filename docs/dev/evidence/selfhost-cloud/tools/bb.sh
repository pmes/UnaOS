#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; R=/home/user/exec/selfsurf; W=/root/unaos-bench/scratch/cloud/wave36
export TD=$W/tgt-selfsurf CH=$S/chome; mkdir -p $S/bb; Z="-Z json-target-spec"; X=$R/unaos/x86_64-unknown-none.json
b(){ n=$1; d=$2; shift 2; t=$(date +%s); cd $R/$d; $S/envrun.sh "$@" > $S/bb/$n.log 2>&1; r=$?; echo "$n rc=$r s=$(($(date +%s)-t)) compiled=$(grep -c '^ *Compiling' $S/bb/$n.log) td=$(du -sm $TD|cut -f1)M :: $(grep -m1 -E '^error' $S/bb/$n.log | cut -c1-200)"; }
b kerndeps unaos/crates/kernel env "RUSTFLAGS=-C panic=abort -C force-frame-pointers=yes" cargo build --offline --locked --release --target ../../x86_64-unaos.json -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem $Z $(grep -v 'unaos-kernel' $S/kern-default.txt | awk '{sub(/^v/,"",$2);print "-p "$1"@"$2}')
b builder unaos/builder cargo build --offline --locked --release
b hostmembers unaos cargo build --offline --locked --release -p net -p rast -p una-abi -p unaos-boot-info -p unaos-xusb-fw
b bootloader unaos/crates/bootloader cargo build --offline --locked --release --target x86_64-unknown-uefi -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem
for u in $R/unaos/crates/user-*; do n=$(basename $u); ld=$(ls $u/*x86.ld 2>/dev/null|head -1)
 case $n in
  user-linux-hello) b $n unaos/crates/$n cargo build --offline --locked --release;;
  user-linux-rust) b $n unaos/crates/$n cargo build --offline --locked --release;;
  *) if [ -n "$ld" ]; then b $n unaos/crates/$n env "RUSTFLAGS=-C link-arg=-T$ld -C link-arg=-z -C link-arg=max-page-size=0x1000" cargo build --offline --locked --release $Z --target $X
     else ld=$(ls $u/*.ld 2>/dev/null|head -1); b $n unaos/crates/$n env "RUSTFLAGS=${ld:+-C link-arg=-T$ld}" cargo build --offline --locked --release $Z; fi;;
 esac; done
b temple unaos/libs/media/temple_core cargo build --offline --locked
b xhcirepro tools/orin-xhci-repro cargo build --offline --locked --release --target aarch64-unknown-uefi -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem
cp -r $R/handlers/helm $S/helmcopy 2>/dev/null; cd $S/helmcopy && $S/envrun.sh cargo build --offline > $S/bb/helm.log 2>&1; echo "helm rc=$?"
