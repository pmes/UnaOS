#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Which system calls an x86_64 UnaOS program makes: each `syscall` instruction with the function it is in and the number
# that was last put in eax before it. "?" where the number comes from a register or from memory.
#
#   unaos/llvm-libc/check/syscalls.sh <program.ELF>
set -euo pipefail
[ "$#" -eq 1 ] || { echo "usage: $0 <program.ELF>" >&2; exit 2; }
objdump -d --no-show-raw-insn "$1" | awk '
    function hex(s,  i, v) { v = 0; for (i = 1; i <= length(s); i++) v = v * 16 + index("0123456789abcdef", substr(s, i, 1)) - 1; return v }
    /^[0-9a-f]+ <.*>:$/ { f = $2; sub(/^</, "", f); sub(/>:$/, "", f); n = "?"; p = "" }
    { i = $2; o = $3 }
    i == "mov" && o ~ /^\$0x[0-9a-f]+,%[er]ax$/ { n = hex(substr(o, 4, index(o, ",") - 4)); next }
    i == "xor" && o == "%eax,%eax" { n = 0; next }
    i == "push" && o ~ /^\$0x/ { p = hex(substr(o, 4)); next }
    i == "pop" && o == "%rax" { n = p == "" ? "?" : p; next }
    i ~ /^(mov|lea|cmov|and|or|add|sub|xor|shl|shr|neg|movz|movs)/ && o ~ /,%(rax|eax)$/ { n = "?"; next }
    i ~ /^call/ { n = "?"; next }
    i == "syscall" { print n, f; n = "?" }' | sort -k1n | uniq -c
