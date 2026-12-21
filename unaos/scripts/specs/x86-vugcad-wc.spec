# x86-vugcad-wc.spec — VUGF2 K2 (CLOSEHOLD) gate, legs 1-3, on the compositor build. The close request, the app menu
# and the sheet are `wc`-only on x86 (sysmenu.rs quit_request / appquit_bound_task), so this leg is its own run:
#
#   QEMU gate:  UNAOS_WC=1 UNAOS_UNAFS=1 UNAOS_VUGCADTYPIST=1 ./arroyo test <secs>   (the banner shows `wc`)
#               -> target/serial.log; transcript target/vugcad-typist.log.
#
# No login: the WC login screen would take the typed keys, and no leg here saves.
#   leg 1  `bg /apps/PULSE.ELF` (never reads CLOSE_REQ), Cmd-Q: the bound kills it.
#   leg 2  `bg /apps/VUGCAD.ELF` (a clean document), Cmd-Q: it exits on the request.
#   leg 3  `bg /apps/VUGCAD.ELF --closehold` (POCKET with an unsaved edit), Cmd-Q: its sheet rises, the bound
#          returns `answer=asked`; Esc answers Cancel; the app prints its own alive line 4 s later (COMPLETE).
#          That no `answer=killed` line for leg 3's owner follows its `answer=asked` line is read by arroyo's
#          `x86_vugcad_k2_order` (an order and an owner this file cannot state): `:: VUGCAD-K2: owner= ... -> PASS ::`.
#
# NOT YET RUN TO A VERDICT on any build (2026-12-15): four wc runs typed nothing usable (LEDGER SR10266), so every
# pin below is unmeasured.
COMPLETE :: VUGCAD: closehold alive after_cancel_ms=4000 ::
REQUIRE \[sysmenu\] quit owner=0x[0-9a-f]+ answer=killed-after-ms=3000 settle=
REQUIRE \[sysmenu\] quit owner=0x[0-9a-f]+ answer=closed after_ms=\d+
REQUIRE \[vugcad\] close dirty=0 -> exit
REQUIRE :: VUGCAD: closehold ready dirty=1 ::
REQUIRE \[vugcad\] close dirty=1 -> sheet token=\d+ r=0
REQUIRE \[sysmenu\] quit owner=0x[0-9a-f]+ answer=asked after_ms=\d+
REQUIRE \[vugcad\] sheet token=\d+ answer=1 -> stay
FORBID \[vugcad\] refused cause=
FORBID :: VUGCAD: no window
