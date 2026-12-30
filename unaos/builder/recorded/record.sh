#!/bin/bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
# record.sh [out [arroyo [function...]]]: what arroyo's own ring-3 functions start. They are lifted out of the script by
# name and run with every program they start replaced by a recorder; nothing is compiled. With no argument it writes
# user-elfs.tsv beside itself, which `builder user-elfs --print` is tested against.
# One line per start: folder, RUSTFLAGS (cargo only), program, arguments, tab-separated, unaos/ written as $W.
# Without names it takes every `build_user_*_x86` that esp_x86 calls, so a new one is recorded too; those that make Linux
# programs are named in OTHER and only noted.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$(realpath -m "${1:-$here/user-elfs.tsv}") arroyo=$(realpath "${2:-$here/../../arroyo}")
[ $# -lt 2 ] && shift $# || shift 2
OTHER=build_user_linux_hello_x86
if [ $# -eq 0 ]; then
    # In the order esp_x86 calls them; its comments name functions too, so they are cut first.
    set -- $(awk '/^esp_x86\(\)/{p=1} p{sub(/#.*/,""); print} p&&/^}/{exit}' "$arroyo" | grep -oE 'build_user_[a-z0-9_]+_x86')
fi
# A ring-3 crate that is built for x86 in a function esp_x86 does not call by name would be missed: name it.
for f in $(awk '/^[a-z_0-9]+\(\)/{f=$1; sub(/\(\).*/,"",f)} /crates\/user-[a-z0-9-]+"/&&/cd /{print f}' "$arroyo" | sort -u); do
    case " $* $OTHER build_one_vug_x86 " in *" $f "*) ;; *) echo "not recorded: $f" ;; esac
done
# A function's lines: one line if it closes on the line it opens on, else to the first closing brace in column 0.
lift() { awk -v f="$1" 'index($0, f "()") == 1 { p = 1; if (/}[ \t]*$/) { print; exit } } p { print } p && /^}/ { exit }' "$arroyo"; }
REAL=$(cd "$(dirname "$arroyo")" && pwd)
T=$(mktemp -d "$(dirname "$out")/record.XXXXXX"); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/w/target" "$T/sys/lib/rustlib/HOST/bin"
# The functions cd into their crate and read nothing else; the folder is a stand-in, so nothing lands in the tree.
for c in "$REAL"/crates/user-*; do mkdir -p "$T/w/crates/$(basename "$c")"; [ -d "$c/res" ] && mkdir -p "$T/w/crates/$(basename "$c")/res"; done
export WORKSPACE_DIR="$T/w" REC="$out" T
: > "$out"
short() { local s="${1//$T\/w/\$W}"; printf %s "${s//$T/\$W/..}"; }
rec() { local d; d=$(pwd); printf '%s\t%s\t%s' "$(short "$d")" "$(short "${RUSTFLAGS-}")" "$1" >> "$REC"; shift; local a; for a in "$@"; do printf '\t%s' "$(short "$a")" >> "$REC"; done; echo >> "$REC"; }
export -f rec short
cargo() { rec cargo "$@"; }
python3() { rec python3 "$@"; }
rustc() { rec rustc "$@"; case "$*" in *sysroot*) echo "$T/sys" ;; *) echo "host: HOST" ;; esac; }
export -f cargo python3 rustc
# objcopy: the last argument is the product; hand over bytes that pass the script's own magic and machine tests.
cat > "$T/sys/lib/rustlib/HOST/bin/llvm-objcopy" <<'OBJ'
#!/bin/bash
rec llvm-objcopy "$@"
for last; do :; done
case "$last" in *hello.bin) printf '\x48\xc7\xc0\x01' > "$last" ;; *) printf '\x7fELF\2\1\1\0\0\0\0\0\0\0\0\0\2\0\x3e\0' > "$last" ;; esac
OBJ
printf '#!/bin/bash\nrec llvm-nm "$@"\n' > "$T/sys/lib/rustlib/HOST/bin/llvm-nm"
chmod +x "$T/sys/lib/rustlib/HOST/bin/"*
COLOR_RED= COLOR_GREEN= COLOR_YELLOW= COLOR_CYAN= COLOR_RESET=
for f in emit_user_syms una_res_stamp build_one_vug_x86 "$@"; do src=$(lift "$f"); [ -n "$src" ] || { echo "no $f in $arroyo" >&2; exit 1; }; eval "$src"; done
user_elf_window_check() { rec user_elf_window_check "$@"; }
for f in $OTHER; do eval "$f() { rec $f; }"; done
for f in "$@"; do "$f" > "$T/said" 2>&1 || { cat "$T/said"; echo "$f failed" >&2; exit 1; }; done
echo "$(wc -l < "$out") starts recorded from $# functions"
