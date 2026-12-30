#!/bin/bash
# vmalist.sh <work dir> [recorded calls]: build vmalist.rs over this tree's vm.rs and run it
h=$(cd "$(dirname "$0")" && pwd); d=${1:?work dir}; mkdir -p "$d"; cp "$h/vmalist.rs" "$d/main.rs"
awk '/^\/\/\/ One mapped range/{p=1}/^\/\/ The user frame pool/{exit}p' "$h/../../../../../unaos/crates/kernel/src/arch/x86_64/linuxabi/vm.rs" | grep -v '^// ----' > "$d/vm_part.rs"
rustc --edition 2024 -O "$d/main.rs" -o "$d/vmalist" 2>&1 | grep -E '^error' -A6; "$d/vmalist" ${2:+"$2"}
