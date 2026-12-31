#!/bin/bash
# roadboot.sh — CHARTER: build tooling (no handler domain). ROADBOOT (LEDGER SR11012): the road of a first boot, end to end.
#
#   ./arroyo test-road            build the card by scripts/image-line.env with UNAOS_BOOTLIST=0, then:
#     boot 1   the card as a USB stick, a blank SATA disk beside it: the first-user form, the recovery words if they are shown,
#              the desktop, `install ssd --dry-run`, `install ssd --write` to its end
#     boot 2   the disk alone: the unlock form if the root is keyed, the login screen, the desktop
#   ./arroyo test-road --keep     the same on the card a former run built (target/road-card.img)
#
# Every key goes through the emulated USB keyboard; nothing signs in by itself: UNAOS_LOGINST, tests-at-boot and census are off.
# What differs from the owner's image and machine: no Wi-Fi firmware files (UNAOS_WIFI_FW_PATH), no toolchain payload (SELFBUILD's staging is
# stubbed, as in twoboot), QEMU's machine and disk, a blank disk where the laptop's holds macOS.
# Exit 0 PASS, 1 FAIL, 2 no verdict (no card, no firmware for the emulator).
U="$1"; shift; T="$U/target"; CARD="$T/road-card.img" SSD="$T/road-ssd.img"; HERE="$U/scripts"
LEN="${UNAOS_ROAD_SECS:-1800}"   # the longest wait for one line
rc=0; bad() { echo "ROAD:   ✖ $*"; rc=1; }; good() { echo "ROAD:   ✔ $*"; }

if [ "$1" != --keep ] || [ ! -f "$CARD" ]; then
    # THE LINE, not the caller's shell: every inherited UNAOS_* goes, but the emulator's machine and this script's own.
    keep="${UNAOS_QEMU_MACHINE:-}"; for v in $(compgen -e UNAOS_); do unset "$v"; done; [ -z "$keep" ] || export UNAOS_QEMU_MACHINE="$keep"
    export UNAOS_WIFI_FW_PATH=/nonexistent; set -a; . "$HERE/image-line.env"; set +a; unset UNAOS_WIFI_FW_PATH
    export UNAOS_BOOTLIST=0 UNAOS_TESTF=0
    rm -f "$T/unaos-x86-card.img" "$CARD"
    ( cd "$U" && ./arroyo test-road --stage ) > "$T/road-stage.out" 2>&1 || { tail -15 "$T/road-stage.out"; echo "ROAD: the card was not built -> NO VERDICT"; exit 2; }
    awk '/BOOTLIST/{print "ROAD: " $0}' "$T/road-stage.out"
    cp --sparse=always "$T/unaos-x86-card.img" "$CARD" || exit 2
fi
fw=""; for p in /usr/share/OVMF/OVMF_CODE.fd /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/edk2-ovmf/x64/OVMF_CODE.fd /usr/share/qemu/OVMF.fd; do [ -f "$p" ] && { fw="$p"; break; }; done
[ -n "$fw" ] && command -v qemu-system-x86_64 >/dev/null || { echo "ROAD: no emulator or no firmware for it -> NO VERDICT"; exit 2; }
. "$HERE/typist.sh"   # TYPIST_TEST_PW
port=4500; while lsof -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; do port=$((port + 1)); done
guest=""; trap '[ -z "$guest" ] || kill "$guest" 2>/dev/null' EXIT

start() { # <log> <drives...>
    log="$1"; shift; rm -f "$log"
    qemu-system-x86_64 -machine "${UNAOS_QEMU_MACHINE:-pc-q35-10.0}" -m 1G -smp 6 -cpu "qemu64,+x2apic" -no-reboot -display none \
        -drive "if=pflash,unit=0,format=raw,readonly=on,file=$fw" -device isa-debug-exit,iobase=0xf4,iosize=0x04 -device qemu-xhci,id=xhci \
        "$@" -device usb-kbd,bus=xhci.0 -qmp "tcp:127.0.0.1:$port,server,nowait" -serial "file:$log" > "$log.qemu" 2>&1 &
    guest=$!
}
stop() { kill "$guest" 2>/dev/null; wait "$guest" 2>/dev/null; guest=""; }
# until_line <secs> <text>...: 0 when a line holds one of the texts; 1 when time is up or the guest is gone
until_line() {
    local end=$(( $(date +%s) + $1 )) t; shift
    while [ "$(date +%s)" -lt "$end" ]; do
        for t in "$@"; do awk -v t="$t" 'index($0, t) { f = 1; exit } END { exit !f }' "$log" 2>/dev/null && { hit="$t"; return 0; }; done
        kill -0 "$guest" 2>/dev/null || return 1
        sleep 1
    done
    return 1
}
key() { python3 "$HERE/qmp_type.py" --port "$port" --connect-timeout 60 --char-delay 0.10 --postwait 0 "$@" >> "$T/road-typist.log" 2>&1 || bad "the typist could not type"; }
need() { # <text> [<text on the same line>]
    local l; l="$(awk -v a="$1" -v b="${2:-}" 'index($0, a) && (b == "" || index($0, b)) { print substr($0, 1, 300); exit }' "$log")"
    if [ -n "$l" ]; then good "$l"; else bad "no line with: $1 ${2:-}"; fi
}
told() { # what else the boot said: never judged here, never hidden
    awk '/PANIC|panicked/ { print "ROAD:   ✖ " substr($0, 1, 240); f = 1 } END { exit f }' "$log" || rc=1
    awk 'index($0, "-> FAIL") || index($0, "FAIL ::") { n++; if (n <= 12) print "ROAD:   also FAIL: " substr($0, 1, 220) } END { print "ROAD:   other FAIL lines in this boot: " n + 0 }' "$log"
}
command_() { # <words>: typed, and seen by the shell
    key --wait "$1" --text "$2" --enter; until_line 90 "cmd=\"$2\"" || bad "the shell never saw: $2"
}

rm -f "$SSD" "$T/road-typist.log"; truncate -s 8G "$SSD"; cp --sparse=always "$CARD" "$T/road-stick.img"
echo "ROAD: boot 1: the card as a USB stick, a blank 8 GiB SATA disk beside it (serial: target/road-1.log)"
start "$T/road-1.log" -drive "if=none,id=card,format=raw,file=$T/road-stick.img" -device usb-storage,bus=xhci.0,drive=card,bootindex=0 \
    -drive "if=none,id=ssd,format=raw,file=$SSD" -device ide-hd,drive=ssd
if until_line "$LEN" '[login] installer: first-user form open'; then
    good "the first-user form is open"
    key --wait 6 --text una --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --enter
    until_line "$LEN" '[login] recovery words shown' '[desktop] built at='
    if [ "$hit" = '[login] recovery words shown' ]; then good "the recovery words are shown"; key --wait 5 --enter; until_line "$LEN" '[desktop] built at='; fi
    need '[desktop] built at='
    until_line 120 '[bootlist] '; need '[bootlist] list=absent path=/boot/TESTS.LIST (nothing runs)'
    command_ 20 'install ssd --dry-run'
    if until_line 300 'verdict=blank'; then
        command_ 10 'install ssd --write'
        until_line "$LEN" ':: SELFINSTALL2:' ':: SELFINSTALL: files='; sleep 15
    fi
    need '[install] target=ahci' 'verdict=blank'; need ':: SELFINSTALL: files=' '-> PASS'; need ':: SELFINSTALL2: plan=2' 'fsck=ok -> PASS'
else bad "the first-user form never opened"; fi
told; stop

if [ "$rc" = 0 ]; then
    echo "ROAD: boot 2: the disk alone (serial: target/road-2.log)"
    start "$T/road-2.log" -drive "if=none,id=ssd,format=raw,file=$SSD" -device ide-hd,drive=ssd,bootindex=0
    hit=""; until_line "$LEN" '[keyboot] unlock form up' '[login] screen open'
    if [ "$hit" = '[keyboot] unlock form up' ]; then good "the unlock form is open"; key --wait 6 --text "$TYPIST_TEST_PW" --enter; until_line "$LEN" '[login] screen open'; fi
    if [ -n "$hit" ]; then
        until_line 30 'power_row=1'; key --wait 8 --text una --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --enter
        until_line 300 '[desktop] built at='; sleep 10
    fi
    need ':: UNAFSX86: root=unafs src=ahci' '-> PASS'; need '[vfs] root = boot volume'; need '[desktop] built at='
    told; stop
else echo "ROAD: boot 2 -> NOT RUN"; fi
rm -f "$T/road-stick.img"
echo "ROAD: $(git -C "$U" rev-parse --short HEAD) boot list off, typed install on a blank SATA disk, start from the disk alone -> $([ "$rc" = 0 ] && echo PASS || echo FAIL)"
exit "$rc"
