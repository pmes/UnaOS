# x86-stria.spec — STRIAHOME Cut 1 (LEDGER SR10270): `tests stria` on a QEMU wire, STRIA.ELF's film leg AND its EDL legs.
#
#   QEMU lane:  UNAOS_TESTS_AT_BOOT= UNAOS_HDA=1 UNAOS_HDATONE=1 UNAOS_STRIA=1 UNAOS_QEMU_FULL=1 \
#               UNAOS_QEMU_EXTRA="-qmp tcp:127.0.0.1:<free port>,server,nowait" ./arroyo test 300
#               then `tests stria` typed after `[vfs] root = boot volume` (scripts/qmp_type.py), -> target/serial.log
#               (runs-cut1.txt ROUND 2 names the knob line and why tests-at-boot is off: the app stick binds after the
#                at-boot battery would have run).
#   FACE LEG (STRIACUT SR10301): it saves and exports, so it needs a folder a program may write. This lane's root is the boot
#               FAT, which no program writes (R99): the end line says `UNSHOWN ... edl_reason=face-no-folder` and this spec
#               is red. It wants a lane with a UnaFS home (QUEUE STRIAFACELANE).
#   Replay:     python3 -I scripts/mbench.py --replay target/serial.log --spec scripts/specs/x86-stria.spec
#
# WHY edl=PASS AND NOT ONLY `-> PASS` (review condition 8): with the self-test's fixture files (STRIA.SELFTEST,
# STRIAEDL.EDL, STRIAREL.WEBM) absent, STRIA.ELF's `trigger()` finds no manifest and plays the film alone; its end line
# can then say `-> PASS` with no `edl=` at all. This spec REQUIRES `edl=PASS`, so a lane whose EDL legs never ran is red.
#
# NOT WIRED: arroyo names no X86_STRIA_SPEC yet (the lane is typed by hand, scratch x86-typed.sh); STRIAHOME-LANE in
# QUEUE.md owes the arroyo arm and the SPEC-COVERAGE marker.
#
# RUN-BY: knobleg — the line above, by hand; mbench --replay on its serial.log

# The film's floor (user-stria main.rs FLOOR_*): gap <= 500 ms, underruns <= 10, a quarter of the pictures shown; a machine
# that cannot decode in real time ends UNSHOWN, which this spec forbids too (red, and named).
# --- the app's one end line: film AND every EDL leg -----------------------------------------------------------------
# foreman's regex dialect refuses back-references; the program says edl=PASS only when both numbers of `edl_live=` are
# equal, and of `sound=` and `face=` (user-stria selftest.rs), so the word holds the equality.
REQUIRE :: STRIA: end -> PASS film=PASS edl=PASS frames=\d+ audio=ok drift_ms=\d+ film_gap_ms=\d+ film_underruns=\d+ film_shown=\d+/\d+ .*edl_pics=20/20 edl_pcm=2/2 .*edl_live=\d+/\d+ .*live_hash=same live_late_ms=-?\d+/-?\d+ edl_surface=ok edl_room=shown edl_room_reel=named edl_dims=refused sound=\d+/\d+ face=\d+/\d+ save=ok export=ok .*window=\d+x\d+ .*
FORBID :: STRIA: end -> (FAIL|UNSHOWN)
# --- the kernel's verdict on the spawn ----------------------------------------------------------------------------
REQUIRE :: STRIAAPP: image=/apps/STRIA\.ELF window=elf .* -> PASS ::
FORBID :: STRIAAPP: .* -> (FAIL|SKIP) ::
# --- the room leg's refusal is named REFUSED (never `-> FAIL`) -------------------------------------------------------
# review B4: the edit's own sum refuses at a 1 MiB room (no `reel=`), and the per-reel admission names the reel at 4 KiB
REQUIRE :: STRIA: open path=\S*STRIAEDL\.EDL -> REFUSED reason=over-room need_kib=\d+ room_kib=1024 ::
REQUIRE :: STRIA: open path=\S*STRIAEDL\.EDL -> REFUSED reason=over-room reel=STRIAREL need_kib=\d+ room_kib=4 ::
FORBID :: STRIA: edl audio refused reason=channels
# --- review B1's go-red: the crafted size is refused, never admitted ------------------------------------------------
REQUIRE :: STRIA: edl dims size=2147483648x3221225472 runs=4 old_need_kib=\d+ -> refused ::
FORBID :: STRIA: (oom|panic)
COMPLETE :: STRIAAPP: image=/apps/STRIA\.ELF
