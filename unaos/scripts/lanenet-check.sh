#!/usr/bin/env bash
# lanenet-check.sh — LANENET (LEDGER SR11320): no test lane gives its guest an open network, and none downloads unasked.
#   ./arroyo test-lanenet      (also in `./arroyo check`)      exit 0 PASS, 1 FAIL, 2 NO VERDICT
# Nothing is booted. (1) The builder prints the network arguments it would give QEMU (`--print-net`) and arroyo prints its own
# (`test-lanenet --args`); sockclose-lane.py's `why_open`, which that lane already asks of a running QEMU, judges them. What
# the builder gives a guest that is no lane's (`./arroyo x86`) must be judged open: that is the control. This check never sets
# UNAOS_TEST_FETCH. (2) Every QEMU start in the lanes' scripts names its
# network, and every download in arroyo stands within five lines below a `lane_need` or a `lane_closed`.
set -u
WS="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
rc=0; bad() { echo "✖ LANENET: $*"; rc=1; }
clean=(env -u ARROYO_LANE -u UNAOS_TEST_FETCH -u UNAOS_NET -u UNAOS_NET_FWD -u UNAOS_USBNET -u UNAOS_NOE1000 -u UNAOS_QEMU_EXTRA -u UNAOS_VNET -u UNAOS_SERIAL_LOG CARGO_NET_OFFLINE=true)

judge() { # arguments on stdin, one a line -> "closed" or the reason
    python3 -B -c 'import importlib.util, sys
s = importlib.util.spec_from_file_location("lane", sys.argv[1]); m = importlib.util.module_from_spec(s); s.loader.exec_module(m)
print(m.why_open(sys.stdin.read().split("\n")) or "closed")' "$WS/scripts/sockclose-lane.py"
}
want() { # what, closed|open, arguments
    local got; got="$(printf '%s\n' "$3" | judge)" || { echo "LANENET: the judge did not run -> NO VERDICT"; exit 2; }
    if [ "$2" = closed ] && [ "$got" != closed ]; then bad "$1: $got"
    elif [ "$2" = open ] && [ "$got" = closed ]; then bad "$1: judged closed, but it is not: the judge is broken"
    else echo "   LANENET: $1 -> $2"; fi
}

(cd "$WS/builder" && "${clean[@]}" cargo build --release -q) || { echo "LANENET: the builder did not build -> NO VERDICT"; exit 2; }
B="$WS/builder/target/release/unaos-builder"; [ -x "$B" ] || B="$WS/target/release/unaos-builder"
net() { (cd "$WS/builder" && "${clean[@]}" "$@" "$B" --print-net); }
for v in A=1 UNAOS_USBNET=1 "UNAOS_USBNET=1 UNAOS_NOE1000=1"; do
    want "builder, a lane, ${v/A=1/no knob}" closed "$(net ARROYO_LANE=1 $v)"
    want "builder, a headless run by hand, ${v/A=1/no knob}" closed "$(net UNAOS_SERIAL_LOG=x $v)"
    want "builder, no lane, ${v/A=1/no knob}" open "$(net $v)"
done
for v in UNAOS_NET=vmnet UNAOS_NET=socket "UNAOS_QEMU_EXTRA=-nic user" "UNAOS_QEMU_EXTRA=-netdev user,id=x"; do
    out="$(net ARROYO_LANE=1 "$v")"; r=$?
    if [ "$r" = 2 ]; then echo "   LANENET: builder, a lane, $v -> refused"; else bad "builder, a lane, $v: not refused (rc $r)"; fi
done

for v in A=1 UNAOS_VNET=1; do
    a="$("${clean[@]}" "$v" "$WS/arroyo" test-lanenet --args | sed -n 's/^VNET_ARG=//p')"
    # `-nic user,restrict=on` is one word for a card and its closed network; the judge knows only the long form.
    [ "$a" != "-nic user,restrict=on" ] || a="-netdev user,restrict=on"
    want "arroyo's own QEMU, ${v/A=1/no knob}" closed "$(printf '%s\n' $a)"
done

# (2) the starts. A start is a line that begins with the emulator's name; it goes on while the lines end in a backslash.
starts=0
for f in arroyo scripts/roadboot.sh scripts/twoboot.sh scripts/boot-leg.sh; do
    while IFS= read -r l; do
        starts=$((starts + 1))
        case "$l" in
            *'${VNET_ARG}'*|*'${LANE_NIC'*|*',restrict=on,'*|*' $nic '*) ;;
            *'-serial mon:stdio -serial null'*) ;;   # kernel8-run: a person's window, no lane, and the machine has no card
            *) bad "$f:${l%%:*}: a QEMU start that does not name its network" ;;
        esac
    done < <(awk '!on && /^[ \t]*qemu-system-[a-z0-9_]+ / { on = 1; b = FNR ":" } on { b = b " " $0; if ($0 !~ /\\$/) { print b; on = 0 } }' "$WS/$f")
done
[ "$starts" -ge 7 ] || { echo "LANENET: only $starts QEMU starts found -> NO VERDICT"; exit 2; }

# the downloads and installs
gets=0
while IFS= read -r l; do
    gets=$((gets + 1)); case "$l" in *" ok") ;; *) bad "arroyo:${l%% *}: a download no lane_need stands before" ;; esac
done < <(awk '/lane_need |lane_closed/ { g = FNR } !/^[ \t]*#/ && !/_sb_missing curl/ && /curl -|git -C "\$1" fetch|rustup target add x86|rustup toolchain install|apt-get install/ && !/^[ \t]*(echo|elif|fix=)/ {
    print FNR, (g && FNR - g <= 5) ? "ok" : "bare" }' "$WS/arroyo")
[ "$gets" -ge 6 ] || { echo "LANENET: only $gets downloads found -> NO VERDICT"; exit 2; }

echo "LANENET: ${starts} QEMU starts, ${gets} downloads read -> $([ "$rc" = 0 ] && echo PASS || echo FAIL)"
exit "$rc"
