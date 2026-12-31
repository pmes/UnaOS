#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# The source folder of a build, never an old one: both build.sh get theirs here. The folder holds a hash of everything
# that UnaOS lays into it (.unaos-source). If it is missing, or is not that of this checkout, the tree is laid anew and
# the files that differ are replaced, so that the build after it makes those again and no others.
#
#   unaos/llvm-libc/source.sh <lay.sh> [--cxx] <llvm-project> <src-dir>
#   unaos/llvm-libc/source.sh --hash                 the hash of this checkout: the C library, libc++ and the compiler
#   unaos/llvm-libc/source.sh --hash-compiler        of what clang and lld are built from alone
#
# <src-dir> belongs to the build: an edit made in it is lost when the checkout changes. Edit in a tree from lay.sh.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
llvm="$here/../llvm"
sums() { # <folder> <names...>
    (cd "$1" && shift && LC_ALL=C find "$@" -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum)
}
digest() { sha256sum | cut -d' ' -f1; }
case "${1:-}" in
    --hash)
        { sums "$here" lay.sh libc compiler-rt llvm-libc.patch kernel-headers cmake; sums "$llvm" lay.sh clang llvm.patch; } | digest
        exit ;;
    --hash-compiler)
        { sums "$llvm" lay.sh clang; awk '/^--- /{ on = /^--- a\/(clang|lld|llvm)\// } on' "$llvm/llvm.patch"; } | digest
        exit ;;
esac
options=()
lay="$1"
shift
[ "${1:-}" != --cxx ] || { options=(--cxx); shift; }
[ "$#" -eq 2 ] || { echo "usage: $0 <lay.sh> [--cxx] <llvm-project> <src-dir>" >&2; exit 2; }
src="$2"
want="$("$0" --hash) ${lay##*/unaos/} ${options[*]:-}"
if [ -e "$src" ] && [ "$(cat "$src/.unaos-source" 2> /dev/null)" = "$want" ]; then
    echo "source: $src is this checkout's"
    exit
fi
# A folder of this name is one that an interrupted run left.
rm -rf "$src.new"
"$lay" "${options[@]}" "$1" "$src.new"
if [ -e "$src" ]; then
    echo "source: $src is not this checkout's; replacing what differs"
    rm -f "$src/.unaos-source"
    python3 -I - "$src.new" "$src" <<'PY'
import filecmp, os, shutil, sys

new, old = sys.argv[1:]


def files(top):
    for folder, folders, names in os.walk(top):
        links = [d for d in folders if os.path.islink(os.path.join(folder, d))]
        for name in names + links:
            yield os.path.relpath(os.path.join(folder, name), top)


def same(a, b):
    if os.path.islink(a) or os.path.islink(b):
        return os.path.islink(a) and os.path.islink(b) and os.readlink(a) == os.readlink(b)
    return os.path.isfile(b) and filecmp.cmp(a, b, shallow=False)


want = set(files(new))
gone = set(files(old)) - want
for name in gone:
    os.remove(os.path.join(old, name))
changed = 0
for name in sorted(want):
    a, b = os.path.join(new, name), os.path.join(old, name)
    if same(a, b):
        continue
    if os.path.lexists(b):
        shutil.rmtree(b) if os.path.isdir(b) and not os.path.islink(b) else os.remove(b)
    os.makedirs(os.path.dirname(b), exist_ok=True)
    shutil.copyfile(a, b, follow_symlinks=False)
    if not os.path.islink(b):
        shutil.copymode(a, b)
    changed += 1
print(f"source: {changed} files replaced or new, {len(gone)} removed")
PY
    rm -rf "$src.new"
else
    mv "$src.new" "$src"
fi
echo "$want" > "$src/.unaos-source"
