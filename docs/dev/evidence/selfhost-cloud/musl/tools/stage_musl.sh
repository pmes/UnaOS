#!/bin/bash
# stage_musl.sh <date>: the unpacked musl payload of that date ($W/musl/<date>/x), laid out as arroyo's build_selfbuild6_x86 lays it out, plus cargo and
# the gcc-ld wrapper; every program that needs musl's loader stands behind a launcher that starts it under ldrun ($S/bin/ldrun)
. $(dirname $0)/env.sh; set -eu
D=$1; X=$W/musl/$D/x; T=$S/t/$D; RC=$X/rustc-nightly-$TRI/rustc; ST=$X/rust-std-nightly-$TRI/rust-std-$TRI/lib/rustlib/$TRI/lib; GB=$TC/lib/rustlib
rm -rf $T; B=$T/sys/lib/rustlib/$TRI/bin; P=$T/sys/real/bin; mkdir -p $T/sys/bin $B/gcc-ld $P/gcc-ld $T/run/bin/gcc-ld $T/run/lld
sh $R/unaos/libs/sys/ldso_core/fixtures/dyn/build.sh $ST/self-contained $T/dyn      # libc.so and libgcc_s.so.1 relinked from the static archives
drv=$(basename $RC/lib/librustc_driver-*.so); $GB/x86_64-unknown-linux-gnu/bin/llvm-objcopy --strip-debug --strip-unneeded $RC/lib/$drv $T/sys/lib/$drv
cp -rl $ST $T/sys/lib/rustlib/$TRI/lib; rm -f $T/sys/lib/rustlib/$TRI/lib/librustc-nightly_rt.*.a
if [ $D = 2026-10-26 ]; then ln -s $GB/src $T/sys/lib/rustlib/src; fi                 # rust-src of the same commit
ln -s ../lib $T/sys/real/lib
cp $RC/bin/rustc $RC/bin/rustdoc $X/cargo-nightly-$TRI/cargo/bin/cargo $RC/lib/rustlib/$TRI/bin/rust-lld $P/; cp $RC/lib/rustlib/$TRI/bin/gcc-ld/ld.lld $P/gcc-ld/
mk() { ln $S/bin/ldrun $T/run/$2; clang -O1 -static -nostdlib -ffreestanding -fno-stack-protector -mno-sse -DRUN="\"$T/run/$2\"" -DDYN="\"$T/dyn\"" -DREAL="\"$P/$1\"" $K/launch.c -o $3; }
for p in rustc rustdoc cargo; do mk $p bin/$p $T/sys/bin/$p; done
mk rust-lld lld/rust-lld $B/rust-lld; mk gcc-ld/ld.lld bin/gcc-ld/ld.lld $B/gcc-ld/ld.lld
cp $B/rust-lld $T/run/bin/rust-lld      # the wrapper starts ../rust-lld beside its own /proc/self/exe
echo "$D staged, $(du -sm $T | cut -f1) MB, driver $(stat -c %s $T/sys/lib/$drv) bytes"
