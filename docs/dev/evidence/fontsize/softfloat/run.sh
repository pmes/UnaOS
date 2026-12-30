#!/bin/bash
# FONTSIZE (LEDGER SR10610): builds font_core for unaos/x86_64-unaos.json (soft-float, no SSE: the x86_64 kernel's own target and
# std flags, release), links it to main.c, and times the jobs on stdin. OUT = a build directory outside the tree. Offline.
set -e
H=$(cd "$(dirname "$0")" && pwd); R=$(cd "$H/../../../../.." && pwd); OUT=${OUT:?set OUT to a build directory}
mkdir -p "$OUT/crate"
sed "s|\.\./\.\./\.\./\.\./\.\./unaos|${CORE:-$R/unaos}|" "$H/Cargo.toml" > "$OUT/crate/Cargo.toml"
cp "$H/lib.rs" "$OUT/crate/"; cp "$R/rust-toolchain.toml" "$OUT/crate/" 2>/dev/null || true
(cd "$OUT/crate" && CARGO_NET_OFFLINE=true CARGO_TARGET_DIR="$OUT/target" cargo build --release --target "$R/unaos/x86_64-unaos.json" \
    -Z build-std=core,compiler_builtins,alloc -Z build-std-features=compiler-builtins-mem -Z json-target-spec 1>&2)
LIB="$OUT/target/x86_64-unaos/release/libfontsize_softfloat.a"
gcc -O2 -no-pie -o "$OUT/bench" "$H/main.c" "$LIB"
objdump -d "$LIB" 2>/dev/null | awk '/%xmm|%ymm/{x++} /__(add|mul)sf3/{f++} END{print "soft-float build: xmm/ymm instructions " x+0 ", calls to __addsf3/__mulsf3 " f+0}'
"$OUT/bench"
