#!/bin/bash
S=/root/unaos-bench/scratch/cloud/wave36/selfsurf; R=/home/user/exec/selfsurf; TD=$S/td-vend; export TD; cd $R
v(){ n=$1; shift; rm -rf $S/vend-$n; t=$(date +%s); $S/envrun.sh cargo vendor --offline --locked --versioned-dirs "$@" $S/vend-$n > $S/vend-$n.cfg 2> $S/vend-$n.log; echo "vendor $n rc=$? s=$(($(date +%s)-t)) crates=$(ls $S/vend-$n 2>/dev/null|wc -l) size=$(du -sm $S/vend-$n 2>/dev/null|cut -f1)M apparent=$(du -sm --apparent-size $S/vend-$n 2>/dev/null|cut -f1)M files=$(find $S/vend-$n -type f 2>/dev/null|wc -l)"; }
v root --manifest-path $R/Cargo.toml
v unaos --manifest-path $R/unaos/Cargo.toml
v builder --manifest-path $R/unaos/builder/Cargo.toml
v kernel --manifest-path $R/unaos/crates/kernel/Cargo.toml
X=""; for l in $(git ls-files | grep 'Cargo.lock$'); do d=$(dirname $l); [ $d = . ] || X="$X -s $R/$d/Cargo.toml"; done
v all --manifest-path $R/Cargo.toml $X
