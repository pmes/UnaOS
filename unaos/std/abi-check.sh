#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# std carries its own small table of UnaOS numbers (library/unaos-abi). Prove every constant and every layout in it
# equal to una-abi's, the table the kernel is built from. The compiler does the comparing; nothing runs.
#
#   unaos/std/abi-check.sh <una-abi lib.rs> <empty work dir>
#
# The names in `pending` may be missing from una-abi (their kernel half is being built): said, not hidden. Any other
# missing name fails. A name is compared as soon as una-abi has it; take it off the list then.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
[ "$#" -eq 2 ] || { echo "usage: $0 <una-abi lib.rs> <empty work dir>" >&2; exit 2; }
una="$1" w="$2" ours="$here/library/unaos-abi/src/lib.rs"
pending=" SYS_WAIT_PID WAIT_NOHANG WAIT_EXITED WAIT_KILLED WAIT_FAULTED WaitStatus
 SYS_SPAWN_REQ SpawnReq HANDLE_NULL SYS_PIPE SYS_STOP_HANDLE SYS_POLL PollItem POLL_READ SYS_START_INFO START_ENV START_PROGRAM START_ARGS SPAWN_BYTES_MAX
 SYS_THREAD_PTR THREAD_PTR_SET SYS_THREAD_START ThreadStart SYS_FUTEX_WAIT_FOR SYS_THREAD_DETACH SYS_QUERY_NUM
 QUERY_CPUS QUERY_BOOT_NS QUERY_PID QUERY_TID SYS_MAP SYS_UNMAP SYS_PROTECT PAGE PROT_NONE PROT_READ PROT_WRITE FUTEX_FOREVER
 SYS_MAP_FILE FILE_DUP_ANY SYS_FILE_OPEN SYS_FILE_READ SYS_FILE_WRITE SYS_FILE_SEEK SYS_FILE_STAT SYS_PATH_STAT SYS_FILE_SET_LEN SYS_FILE_SYNC
 SYS_FILE_CLOSE SYS_FILE_DUP SYS_FILE_LIST ListEntry SYS_FOLDER_MAKE SYS_FOLDER_REMOVE SYS_PATH_RENAME
 SYS_PATH_REMOVE SYS_FOLDER_GET SYS_FOLDER_SET FILE_O_READ FILE_O_WRITE FILE_O_APPEND FILE_O_CREATE FILE_O_CREATE_NEW FILE_O_TRUNCATE
 FILE_AT_POS FILE_SEEK_START FILE_SEEK_CURRENT FILE_SEEK_END FILE_KIND_FILE FILE_KIND_FOLDER FILE_KIND_CONSOLE FileStat STAT_HAS_CREATED STAT_HAS_ACCESSED
 EXDEV EMFILE ESPIPE ENAMETOOLONG ENOTEMPTY ETIMEDOUT "
{
    echo '#![allow(clippy::all)]'
    # Constants: same type (the array) and same value.
    awk -v pending="${pending//$'\n'/}" '
        NR == FNR { if ($1 == "pub" && ($2 == "const" || $2 == "struct")) { n = $3; sub(/[:<].*/, "", n); has[n] = 1 } next }
        $1 == "pub" && ($2 == "const" || $2 == "struct") {
            n = $3; sub(/[:<].*/, "", n)
            if (!has[n]) {
                if (index(pending, " " n " ")) { late = late " " n; next }
                print "abi-check: una-abi has no " n > "/dev/stderr"; bad = 1; next
            }
            if ($2 == "const") printf "const _: () = { let a = [ours::%s, una::%s]; assert!(a[0] == a[1], \"%s\") };\n", n, n, n
            else s = n
        }
        s && /^    pub [a-z]+: / {
            f = $2; sub(/:/, "", f)
            printf "const _: () = assert!(std::mem::offset_of!(ours::%s, %s) == std::mem::offset_of!(una::%s, %s), \"%s.%s\");\n", s, f, s, f, s, f
        }
        s && /^}/ {
            printf "const _: () = assert!(size_of::<ours::%s>() == size_of::<una::%s>(), \"%s\");\n", s, s, s; s = ""
        }
        END { if (late) print "abi-check: una-abi does not have these yet:" late > "/dev/stderr"; exit bad }' "$una" "$ours"
} > "$w/check.rs"
cd "$here"
rustc --edition 2021 --crate-type rlib --crate-name una --cap-lints allow --emit metadata -o "$w/libuna.rmeta" "$una"
rustc --edition 2024 --crate-type rlib --crate-name ours --emit metadata -o "$w/libours.rmeta" "$ours"
rustc --edition 2024 --crate-type lib --crate-name check --emit metadata -o "$w/libcheck.rmeta" \
    --extern ours="$w/libours.rmeta" --extern una="$w/libuna.rmeta" "$w/check.rs"
echo "abi-check: $(grep -c assert "$w/check.rs") comparisons with una-abi hold"
