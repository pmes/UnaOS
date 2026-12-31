# SPDX-License-Identifier: GPL-3.0-or-later
# Copyright (C) 2026 The Architect & Una
#
# Compares what a copy of the UnaOS call table says with what the kernel says.
#
#   awk -v side=C -f unaos/std/abi-diff.awk <the kernel's facts> <the copy's facts>
#
# One fact a line, in any order. Names are una-abi's; numbers are decimal, unsigned and 64 bits wide.
#
#   call <number> <name> args <n> <name1>,<name2>,...     (`args 0`, and no names, for a call without arguments)
#   struct <name> size <n>
#   field <struct>.<field> offset <n> size <n>
#   const <NAME> <value>
#
# A side that gives no names for a call's arguments is compared by their number, and the last line says how often.
# abi-check.sh makes the kernel's facts, and there `count <name> <n>` too: how many arguments a comment of una-abi gives
# a call that is not in its `CALLS`.
#
#   DIFFERENT      the two disagree                                                   exit 1
#   KERNEL ABSENT  the copy has it and una-abi does not yet: nothing was compared     exit 3, if nothing is different
#   COPY ABSENT    a call from 82 to 146 that una-abi has and the copy does not (only said), or a field of a struct
#                  that the copy does have (exit 1)
BEGIN {
    # The call that takes each struct.
    split("WaitStatus SYS_WAIT_PID ThreadStart SYS_THREAD_START SpawnReq SYS_SPAWN_REQ SpawnArg SYS_SPAWN_REQ " \
          "SpawnHandle SYS_SPAWN_REQ " \
          "PollItem SYS_POLL FileStat SYS_FILE_STAT ListEntry SYS_FILE_LIST FileTimes SYS_FILE_SET_TIMES " \
          "NetAddr SYS_NET_BIND NetMsg SYS_NET_SEND NetGroup SYS_NET_GROUP " \
          "RenameAt SYS_RENAME_AT VolumeStat SYS_VOLUME_STAT", u, " ")
    for (i = 1; i in u; i += 2) call_of[u[i]] = " (" u[i + 1] ")"
    if (side == "") side = "the copy"
}
{
    name = $1 == "call" ? $3 : $2
    owner = name
    sub(/\..*/, "", owner)
    fact = $0
    sub(/^[^ ]+ [^ ]+ /, "", fact)
    if ($1 == "call") fact = $2 " args " $5 " " $6
}
function differ(copy, kern) {
    printf "DIFFERENT      %s %s%s: %s has %s, the kernel %s\n", $1, name, call_of[owner], side, copy, kern
    different++
}
NR == FNR {
    kernel[$1, name] = fact
    if ($1 == "const" && name ~ /^SYS_/) number[$3] = name
    if ($1 == "field") fields[owner] = fields[owner] " " name
    next
}
{
    if ($1 == "call") mine[$2] = 1
    if ($1 == "const" && name ~ /^SYS_/) mine[$3] = 1
    if ($1 == "field") got[name] = 1
    if ($1 == "struct") structs[name] = 1
}
($1, name) in kernel {
    if ($1 == "call" && $5 > 0) {
        split(kernel[$1, name], k, " ")
        if ($6 == "" || k[4] == "") {
            nameless++
            kernel[$1, name] = k[1] " args " k[3] " "
            fact = $2 " args " $5 " "
        }
    }
    if (kernel[$1, name] == fact) same++; else differ(fact, kernel[$1, name])
    next
}
$1 == "call" && ("const", name) in kernel {
    if (kernel["const", name] != $2) differ("number " $2, kernel["const", name])
    else if (("count", name) in kernel) {
        if (kernel["count", name] == $5) { same++; if ($5 > 0) nameless++ } else differ($5 " arguments", kernel["count", name] ", by its comment")
    } else {
        print "KERNEL ABSENT  the arguments of " name
        absent++
    }
    next
}
$1 == "call" || ($1 == "const" && name ~ /^SYS_/) {
    n = $1 == "call" ? $2 : $3
    if (n in number) {
        if (!(n in renamed)) differ("number " n, "calls that " number[n])
        renamed[n] = 1
        next
    }
}
$1 == "field" {
    if (("struct", owner) in kernel) differ(fact, "no such field")
    next
}
!(name in told) {
    print "KERNEL ABSENT  " name call_of[owner]
    told[name] = 1
    absent++
}
END {
    for (s in structs) {
        n = split(fields[s], f, " ")
        for (i = 1; i <= n; i++) if (!(f[i] in got)) {
            print "COPY ABSENT    field " f[i] call_of[s] ": the kernel has " kernel["field", f[i]]
            different++
        }
    }
    for (n = 82; n <= 146; n++) if ((n in number) && !(n in mine)) print "COPY ABSENT    " number[n] " " n
    printf "abi-check: %d the same, %d different, %d the kernel does not have yet%s\n", same, different, absent, \
        nameless ? "; " nameless " calls without argument names on one side" : ""
    exit different ? 1 : absent ? 3 : 0
}
