#!/bin/bash
# roadboot.sh — CHARTER: build tooling (no handler domain). ROADBOOT (LEDGER SR11012): the road of a first boot, end to end.
#
#   ./arroyo test-road beside|blank [--keep]
#     the card is built by scripts/image-line.env with UNAOS_BOOTLIST=0 (--keep: the one a former run built, target/road-card.img), then:
#     boot 1   the card as a USB stick, a SATA disk beside it: the first-user form, the recovery words if they are shown, the desktop,
#              `install ssd --dry-run`, then the write to its end. beside: the disk holds a Mac's EFI and APFS partitions and free
#              space, and `install ssd --write --beside <the token the dry run printed>` is typed. blank: an empty disk, `--write`.
#     boot 2   the disk alone: the unlock form if the root is keyed, the login screen, the desktop
#   ./arroyo test-road cut|cut-blank [--keep]    as beside, as blank, but the machine goes off in the middle of the copy; then the stick is
#     started again (its volume has its key by now), the dry run and the plain write are typed, and the install has to end. The emulator
#     is ended, so what the guest had written stays on the disk: a drive that loses its own cache is not shown.
#   ./arroyo test-road later stick|disk|words    on what `test-road beside` left (road-ssd-beside.img and road-stick.img):
#     stick, disk: both attached, the firmware starting the one named; which volume becomes the root, and what the other is taken for.
#     words: the disk alone, unlocked by the 24 recovery words in target/road-words.txt. The kernel never prints them: whoever
#     runs this reads them off target/road-beside-2-recovery-words.png, as a person at the machine would off the screen.
#   Pictures of each step: target/road-<kind>-<n>-<step>.png
#
# Every key goes through the emulated USB keyboard; nothing signs in by itself: UNAOS_LOGINST, tests-at-boot and census are off.
# What differs from the owner's image and machine: no Wi-Fi firmware files (UNAOS_WIFI_FW_PATH), no toolchain payload (SELFBUILD's staging is
# stubbed, as in twoboot), QEMU's machine and disk, a stand-in for macOS (its partition table, a loader file, an APFS head).
# Exit 0 PASS, 1 FAIL, 2 no verdict (no card, no firmware for the emulator).
U="$1"; KIND="${2:-beside}"; shift 2; T="$U/target"; CARD="$T/road-card.img" SSD="$T/road-ssd-$KIND.img"; DISK=blank; case "$KIND" in beside|cut) DISK=beside;; blank|cut-blank|later) ;; *) echo "ROAD: beside, blank, cut, cut-blank or later"; exit 2;; esac; HERE="$U/scripts"
LEN="${UNAOS_ROAD_SECS:-1800}"   # the longest wait for one line
rc=0; bad() { echo "ROAD:   ✖ $*"; rc=1; }; good() { echo "ROAD:   ✔ $*"; }

[ "$KIND" != later ] || { [ -f "$CARD" ] && [ -f "$T/road-ssd-beside.img" ] && [ -f "$T/road-stick.img" ]; } || { echo "ROAD: no finished test-road beside to go on from -> NO VERDICT"; exit 2; }
if [ "$KIND" != later ] && [ "${1:-}" != --keep ] || [ ! -f "$CARD" ]; then
    # THE LINE, not the caller's shell: every inherited UNAOS_* goes, but the emulator's machine and this script's own.
    keep="${UNAOS_QEMU_MACHINE:-}"; for v in $(compgen -e UNAOS_); do [ "$v" = UNAOS_TEST_FETCH ] || unset "$v"; done; [ -z "$keep" ] || export UNAOS_QEMU_MACHINE="$keep"
    export UNAOS_WIFI_FW_PATH=/nonexistent; set -a; . "$HERE/image-line.env"; set +a; unset UNAOS_WIFI_FW_PATH
    export UNAOS_BOOTLIST=0 UNAOS_TESTF=0
    rm -f "$T/unaos-x86-card.img" "$CARD"
    ( cd "$U" && ./arroyo test-road stage ) > "$T/road-stage.out" 2>&1 || { tail -15 "$T/road-stage.out"; echo "ROAD: the card was not built -> NO VERDICT"; exit 2; }
    awk '/BOOTLIST/{print "ROAD: " $0}' "$T/road-stage.out"
    cp --sparse=always "$T/unaos-x86-card.img" "$CARD" || exit 2
fi
fw=""; for p in /usr/share/OVMF/OVMF_CODE.fd /usr/share/edk2/ovmf/OVMF_CODE.fd /usr/share/edk2-ovmf/x64/OVMF_CODE.fd /usr/share/qemu/OVMF.fd; do [ -f "$p" ] && { fw="$p"; break; }; done
[ -n "$fw" ] && command -v qemu-system-x86_64 >/dev/null || { echo "ROAD: no emulator or no firmware for it -> NO VERDICT"; exit 2; }
. "$HERE/typist.sh"   # TYPIST_TEST_PW
port=4500; while lsof -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; do port=$((port + 1)); done
guest=""; trap '[ -z "$guest" ] || kill "$guest" 2>/dev/null' EXIT

nic="-nic user,restrict=on"; [ "${UNAOS_TEST_FETCH:-}" != 1 ] || nic=""   # LANENET (SR11320): with no word about it QEMU gives the guest an open network
start() { # <log> <drives...>
    log="$1"; shift; rm -f "$log"
    qemu-system-x86_64 -machine "${UNAOS_QEMU_MACHINE:-pc-q35-10.0}" -m 1G -smp 6 -cpu "qemu64,+x2apic" -no-reboot -display none \
        -drive "if=pflash,unit=0,format=raw,readonly=on,file=$fw" -device isa-debug-exit,iobase=0xf4,iosize=0x04 -device qemu-xhci,id=xhci \
        "$@" $nic -device usb-kbd,bus=xhci.0 -qmp "tcp:127.0.0.1:$port,server,nowait" -serial "file:$log" > "$log.qemu" 2>&1 &
    guest=$!
}
stop() { kill "$guest" 2>/dev/null; wait "$guest" 2>/dev/null; guest=""; }
# until_line <secs> <text>...: 0 when a line holds one of the texts; 1 when time is up or the guest is gone
until_line() {
    local end=$(( $(date +%s) + $1 )) t; shift
    while [ "$(date +%s)" -lt "$end" ]; do
        for t in "$@"; do awk -v t="$t" 'BEGIN { t = tolower(t) } index(tolower($0), t) { f = 1; exit } END { exit !f }' "$log" 2>/dev/null && { hit="$t"; return 0; }; done
        kill -0 "$guest" 2>/dev/null || return 1
        sleep 1
    done
    return 1
}
until_nth() { # <secs> <n> <text>: 0 when <n> lines hold the text
    local end=$(( $(date +%s) + $1 ))
    while [ "$(date +%s)" -lt "$end" ]; do
        awk -v t="$3" -v n="$2" 'index($0, t) { c++ } END { exit !(c >= n) }' "$log" 2>/dev/null && return 0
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
root_is() { # <disk or nothing>: the system volume is the root. A locked one is not yet when UNAFSX86 is printed: its unlock, and the accounts read from it.
    if awk 'index($0, "[keyboot] hold OPEN root=keyed") { f = 1 } END { exit !f }' "$log"; then
        need "[keyboot] root unlocked handle=$1" 'bound=now'; need '[users] seat store=unafs:/system/USERS.DAT src=unafs users=1'; need '[users] home=/home/una exists volume=unafs'
    else need ":: UNAFSX86: root=unafs src=$1" '-> PASS'; fi
    need '[vfs] root = boot volume' " source=$1"   # and the start files are that disk's too
}
told() { # what else the boot said: never judged here, never hidden
    awk '/PANIC|panicked/ { print "ROAD:   ✖ " substr($0, 1, 240); f = 1 } END { exit f }' "$log" || rc=1
    # A person's road: a warning over it is a fault of the road, though every other line is good.
    # Two are not errors, though they stay like one: the ending, and "Two disks" when two disks with UnaOS are attached.
    [ "$KIND" = later-sick ] || awk -v two="$([ "$KIND" = later-stick ] || [ "$KIND" = later-disk ]; echo $?)" '/\[notice\] route title=/ && / kind=error/ && !/title=UnaOS is installed / && !(two == 0 && /title=Two disks with UnaOS /) { print "ROAD:   ✖ he is told: " substr($0, 1, 160); f = 1 } END { exit f }' "$log" || rc=1
    awk '/\[notice\] route title=UnaOS is installed/ { w = $0 } w != "" && /\[dialog\] open / { w = "" } END { if (w != "") { print "ROAD:   ✖ the ending never came on the screen (no dialog opened after it): " substr(w, 1, 160); exit 1 } }' "$log" || rc=1
    # The USB pump over its bound (`sessionwedge.rs`, 2 s): the keyboard and the stick stand still.
    awk '/:: PUMPWEDGE:/ { print "ROAD:   ✖ the USB pump stood still: " substr($0, 1, 240); f = 1 } END { exit f }' "$log" || rc=1
    # Saving stopped: red with or without a dialog. Without one nobody was told, which is the worse of the two.
    # (`later sick` makes the disk silent on purpose: there it is only said.)
    if [ "$KIND" = later-sick ]; then awk '/\[unafs\] writes (paused|open)/ { print "ROAD:   says: " substr($0, 1, 200) }' "$log"; else awk '/\[unafs\] writes paused/ { print "ROAD:   ✖ saving stopped: " substr($0, 1, 200); f = 1 } END { exit f }' "$log" || rc=1; fi
    awk 'index($0, "-> FAIL") || index($0, "FAIL ::") { n++; if (n <= 12) print "ROAD:   also FAIL: " substr($0, 1, 220) } END { print "ROAD:   other FAIL lines in this boot: " n + 0 }' "$log"
}
shot() { # <step>: what a person sees now
    python3 "$HERE/qmp_type.py" --port "$port" --connect-timeout 60 --text '' --wait 1 --postwait 1 --out "$T/road-$KIND-$1.png" >> "$T/road-typist.log" 2>&1 || bad "no picture of $1"
}
ending() { # <step>: the ending's own words are in the kept picture; the log's shown=1 is not asked
    local said held="$HERE/road-ending"
    said="$(awk '/\[install\] ending shown=/ { s = $0; sub(/.* text=/, "", s); sub(/\r$/, "", s); t = s } END { print t }' "$log")"
    if [ -z "$said" ]; then bad "the install said no ending"
    elif [ "$said" != "$(cat "$held.txt")" ]; then bad "the ending has other words than scripts/road-ending.txt: look at $1, then cut a new piece (roadpic.py): $said"
    elif python3 -B "$HERE/roadpic.py" find "$T/road-$KIND-$1.png" "$held.png" >> "$T/road-typist.log" 2>&1; then good "the ending's words are in the picture $1"
    else bad "the ending's words are not in the picture $1"; fi
}
command_() { # <words>: typed, and seen by the shell
    key --wait "$1" --text "$2" --enter; until_line 90 "cmd=\"$2\"" || bad "the shell never saw: $2"
}

sign_in() { # from the start of a machine that has its user, to the desktop
    hit=""; if until_line 300 '[keyboot] '; then until_line "$LEN" '[keyboot] unlock form up' '[login] screen open'; else shot 6-no-start; bad "the disk alone starts no kernel in 300 s"; awk 'NF { l = $0 } END { print "ROAD:   the last serial line: " substr(l, 1, 200) }' "$log"; fi
    if [ "$hit" = '[keyboot] unlock form up' ]; then good "the unlock form is open"; sleep 4; shot 6-unlock; if [ -n "${words:-}" ]; then key --wait 1 --chord tab; sleep 2; shot 6-unlock-words; key --wait 1 --text "$words" --enter; else key --wait 1 --text "$TYPIST_TEST_PW" --enter; fi; until_line "$LEN" '[login] screen open'; fi
    if [ -n "$hit" ]; then
        until_line 30 'power_row=1'; sleep 6; shot 7-login; key --wait 1 --text una --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --enter
        until_line 300 '[desktop] built at='; sleep 15; shot 8-installed-desktop
    fi
}

if [ "$KIND" = later ]; then
    WHAT="${1:-stick}"; KIND="later-$WHAT"; ssd="$T/road-later.img"; stick="$T/road-later-stick.img"; words=""; : > "$T/road-typist.log"; rm -f "$T/road-$KIND"-*.png
    cp --sparse=always "$T/road-ssd-beside.img" "$ssd"; cp --sparse=always "$T/road-stick.img" "$stick"
    a=""; b=""; case "$WHAT" in again|sick) b=,bootindex=0;; stick) a=,bootindex=0; b=,bootindex=1;; disk) a=,bootindex=1; b=,bootindex=0;; words) b=,bootindex=0; words="$(tr -s ' \n' ' ' < "$T/road-words.txt" | sed 's/^ //; s/ $//')";; *) echo "ROAD: stick, disk, words, again or sick"; exit 2;; esac
    [ "$WHAT" != words ] || [ "$(wc -w <<< "$words")" = 24 ] || { echo "ROAD: target/road-words.txt does not hold 24 words -> NO VERDICT"; exit 2; }
    set -- -drive "if=none,id=ssd,format=raw,file=$ssd" -device "ide-hd,drive=ssd$b"
    case "$WHAT" in words|again|sick) ;; *) set -- "$@" -drive "if=none,id=card,format=raw,file=$stick" -device "usb-storage,bus=xhci.0,drive=card$a" ;; esac
    echo "ROAD: later: $WHAT (serial: target/road-$KIND-1.log)"; start "$T/road-$KIND-1.log" "$@"; sign_in
    awk '/BdsDxe: start|\[bootdisk\]|\[vfs\] root|UNAFSX86: root|\[keyboot\] (hold|root)|\[automount\]|candidate|twin|TWIN/ { if (n++ < 40) print "ROAD:   says: " substr($0, 1, 260) }' "$log"
    # TWINROOT (SR11118): the system volume is the one of the disk the computer was started from.
    case "$WHAT" in stick) root_is global;; *) root_is ahci;; esac; need '[desktop] built at='; [ "$WHAT" != words ] || need '[keyboot] root unlocked' 'via=words'
    if [ "$WHAT" = again ]; then # Log Out, and the same person again in one start: nothing is built anew
        need '[session] opened user=una'; until_nth 120 1 '[unafs] name-index ' || bad "the first sign-in never asked for the name index"
        n="$(awk 'index($0, "[login] screen open") { c++ } END { print c + 1 }' "$log")"
        command_ 2 logout; until_nth 120 "$n" '[login] screen open' || bad "Log Out brought no sign-in screen"
        sleep 6; shot 9-login-again; key --wait 1 --text una --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --enter
        until_nth 300 2 '[session] opened user=una' || bad "the second sign-in opened no session"
        sleep 90; shot 9-desktop-again
        awk '/\[session\] opened user=una/ { n++ } /\[unafs\] name-index / { print "ROAD:   says: sign-in " n + 0 ": " substr($0, 1, 200); if (/built/ && k) f = 1; k++ } END { if (f) { print "ROAD:   ✖ the name index was built again"; exit 1 } if (k < 2) { print "ROAD:   ✖ the second sign-in never asked for the name index"; exit 1 } }' "$log" || rc=1
    fi
    if [ "$WHAT" = sick ]; then # the disk faults on an image that writes its SATA root: the flush and the UnaFS parts, which test-install's partition leg has not
        unrun=""
        for t in diskslow disksick; do
            command_ 2 "tests $t"; until_line 400 ":: ${t^^}: disk=" || bad "tests $t ended with no line"
            until_line 20 "[tests] fixture=$t on=" || true   # said after the verdict
            # On the drawing task a disk command is given up after 99 ms by design, and these ask for waits of 1600 ms and more:
            # there the answer says nothing about the disk (the seat's class, 2026-12-31). On any other task it is judged.
            awk -v t=":: ${t^^}: disk=" -v on="[tests] fixture=$t on=render " 'index($0, t) { v = $0; ok = /-> PASS ::/ } index($0, on) { r = 1 } END { print "ROAD:   " (ok ? "✔" : r && v != "" ? "NOT RUN reason=fixture-on-render:" : "✖") " " v; exit ok ? 0 : r && v != "" ? 3 : 1 }' "$log" || { [ $? = 3 ] && unrun="$unrun $t" || rc=1; }
        done
    fi
    told; stop
    if [ "$WHAT" = stick ]; then   # the disk's system volume was not written: compared from outside, from its first sector on
        at="$(awk '/\[install\]   p2 unafs lba / { s = $0; sub(/.* lba /, "", s); sub(/\..*/, "", s); print s; exit }' "$T/road-beside-1.log")"
        if [ -n "$at" ] && cmp -s -i "$((at * 512))" "$ssd" "$T/road-ssd-beside.img"; then good "the disk's system volume is as it was, every byte"; else bad "the disk's system volume was written, or its place is not known (${at:-none})"; fi
    fi
    rm -f "$ssd" "$stick"
    echo "ROAD: kernel $(awk '/match=\/KERNEL.ELF/ { s = $0; sub(/.* sha=/, "", s); sub(/ .*/, "", s); print s; exit }' "$log") later, $WHAT -> $([ "$rc" = 0 ] || echo FAIL; [ "$rc" != 0 ] || [ -n "${unrun:-}" ] || echo PASS)${unrun:+ NOT RUN reason=fixture-on-render:$unrun}"
    [ "$rc" != 0 ] || [ -z "${unrun:-}" ] || rc=3   # never a pass
    exit "$rc"
fi

rm -f "$SSD" "$T"/road-"$KIND"-*.png "$T/road-typist.log"
if [ "$DISK" = beside ]; then
    ( cd "$U" && ./arroyo test-road stranger "$SSD.mac" ) || { echo "ROAD: the Mac stand-in was not made -> NO VERDICT"; exit 2; }
    cp --sparse=always "$SSD.mac" "$SSD" || exit 2
else truncate -s 8G "$SSD"; fi
cp --sparse=always "$CARD" "$T/road-stick.img"
echo "ROAD: boot 1: the card as a USB stick, a SATA disk beside it ($KIND) (serial: target/road-$KIND-1.log)"
both() { start "$1" -drive "if=none,id=card,format=raw,file=$T/road-stick.img" -device usb-storage,bus=xhci.0,drive=card,bootindex=0 \
    -drive "if=none,id=ssd,format=raw,file=$SSD" -device ide-hd,drive=ssd; }
dry_run() { # sets $token beside
    sleep 15; shot "$1-desktop"; command_ 5 'install ssd --dry-run'
    if [ "$DISK" = beside ]; then until_line 300 '[install] beside token='; else until_line 300 '[install] target=ahci'; fi
    sleep 10; shot "$1-dry-run"
    token="$(awk 'index($0, "[install] beside token=") { s = substr($0, index($0, "token=") + 6); sub(/[ \t\r].*$/, "", s); print s; exit }' "$log")"
}
write_it() { # types the write the dry run named
    if [ "$DISK" = blank ]; then command_ 1 'install ssd --write'
    elif [ -n "$token" ]; then command_ 1 "install ssd --write --beside $token"
    else bad "the dry run printed no token"; return 1; fi
}
ended() { local no='beside REFUSED'; [ "$DISK" = beside ] || no='[install] REFUSED target=ahci'
    until_line "$LEN" ':: SELFINSTALL: files=' "$no" 'table=fail' 'table=not-written' 'esp=fail'; sleep 15; shot "$1-installed"; ending "$1-installed"; }
both "$T/road-$KIND-1.log"
if until_line "$LEN" '[login] installer: first-user form open'; then
    good "the first-user form is open"
    sleep 4; shot 1-first-user; key --wait 1 --text una --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --chord tab; key --wait 1 --text "$TYPIST_TEST_PW" --enter
    until_line "$LEN" '[login] recovery words shown' '[desktop] built at='
    if [ "$hit" = '[login] recovery words shown' ]; then good "the recovery words are shown"; sleep 4; shot 2-recovery-words; key --wait 1 --enter; until_line "$LEN" '[desktop] built at='; fi
    need '[desktop] built at='
    until_line 120 '[bootlist] '; need '[bootlist] list=absent path=/boot/TESTS.LIST (nothing runs)'
    dry_run 3; write_it
    case "$KIND" in cut*)
        if until_line "$LEN" '[install] unafs mirror 2048/'; then good "the machine goes off after 2048 MiB of the copy"; else bad "the copy never came to 2048 MiB"; fi
        told; stop
        echo "ROAD: boot 1 again: the stick, after the cut (serial: target/road-$KIND-again.log)"
        both "$T/road-$KIND-again.log"; sign_in; need '[desktop] built at='
        dry_run 9
        # Recorded, not judged: the plain write, which on a disk with another system is never the way.
        if [ "$DISK" = beside ]; then command_ 1 'install ssd --write'; sleep 20; shot 9-plain-write; fi
        write_it && ended 9
        [ "$DISK" = blank ] || need '[install] beside again=1' ;;
    *) ended 5 ;; esac
    if [ "$DISK" = beside ]; then need ':: INSTALL4: beside port=' 'table=ok old=2/2 untouched=3/3'; need ':: INSTALL4: beside port=' 'fsck=ok'
    else need ':: SELFINSTALL2: plan=2' 'fsck=ok boot_pick='; fi
    need ':: SELFINSTALL: files=' '-> PASS'
    awk '/\[install\].*(fsck|keyed|FAILED|REFUSED|refused|again=|table=)/ { print "ROAD:   says: " substr($0, 1, 260) }' "$log"
    if awk '(index($0, "[bootlist]") && !index($0, "list=absent")) || index($0, ":: BOOTLIST:") { print "ROAD:   ✖ a test ran: " substr($0, 1, 200); f = 1 } END { exit !f }' "$log"; then rc=1; else good "no line of the test list in this boot"; fi
else bad "the first-user form never opened"; fi
told; stop
if [ "$DISK" = beside ]; then ( cd "$U" && ./arroyo test-road image "$SSD.mac" "$SSD" ) | sed 's/^/ROAD:   /'; [ "${PIPESTATUS[0]}" = 0 ] || bad "the disk image, read from outside"; fi
files="$(python3 - "$SSD" <<'PY'
import struct, sys   # the start of the boot partition the installer made, in bytes
f = open(sys.argv[1], 'rb'); f.seek(1024); a = f.read(128 * 128)
print(next((struct.unpack_from('<Q', a, i + 32)[0] * 512 for i in range(0, 128 * 128, 128) if a[i + 56:i + 128].decode('utf-16-le', 'replace').rstrip('\0') == 'UNAOS-ESP'), ''))
PY
)"
[ -z "$files" ] || files="$(mdir -b -i "$SSD@@$files" ::EFI/BOOT 2>&1 | tr '\n' ' ')"
case "$files" in *BOOTX64.EFI*) good "the new boot partition holds: $files";; *) bad "the new boot partition has no start file; EFI/BOOT holds: ${files:-nothing}";; esac

# Boot 2 runs after a failed install too: what the machine then shows is part of the answer.
if [ "$(du -k "$SSD" | cut -f1)" -gt 4096 ]; then
    echo "ROAD: boot 2: the disk alone (serial: target/road-$KIND-2.log)"
    start "$T/road-$KIND-2.log" -drive "if=none,id=ssd,format=raw,file=$SSD" -device ide-hd,drive=ssd,bootindex=0
    sign_in
    root_is ahci; need '[desktop] built at='
    told; stop
else echo "ROAD: boot 2 -> NOT RUN"; fi
rm -f "$SSD.mac"   # the stick and the disk stay for `test-road later`
# The kernel is the card's own (--keep takes a former build's), named by itself; the lane's commit beside it.
echo "ROAD: kernel $(awk '/match=\/KERNEL.ELF/ { s = $0; sub(/.* sha=/, "", s); sub(/ .*/, "", s); print s; exit }' "$T/road-$KIND-1.log") lane $(git -C "$U" rev-parse --short HEAD) boot list off, typed install ($KIND), start from the disk alone -> $([ "$rc" = 0 ] && echo PASS || echo FAIL)"
exit "$rc"
