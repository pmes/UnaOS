# x86-aether.spec — AETHERLANE (rmbp-ledger B1004): `tests aether` on a QEMU wire — the SR109 drive and the PDF4KERNEL
# (B999) fixture PDF, scored by a verb for the first time.
#
#   QEMU gate:  UNAOS_WC=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1 ./arroyo test 300 -> target/serial.log
#               (`x86_pick_capture_spec`'s AETHERLANE arm replays this file: UNAOS_AETHER + UNAOS_WC, no medium or
#                lane knob; x86-test.spec's COMPLETE stays the completion source, as on x86-wc.)
#
# WHAT RUNS. No typist: `tests aether` (crates/kernel/src/aether.rs `selftest` -> `drive` -> `chrome`) is driven by the
# KERNEL — it pushes the operator's keys and pointer into AETHER.ELF's ring and reads each step's verdict tail off the
# serial seam. Under tests-at-boot (the `./arroyo test` head case) `tests::register` runs it at registration. Tail 13
# types Ctrl+L /system/doc/fixture.pdf (the builder's `stage_welcome` stages crates/user-aether/doc/*.pdf) and
# `pdf_verdict` prints `:: AETHERPDF: tail=Some("PASS pages=2 …") -> PASS ::` beside SR109's `:: AETHERAPP: … ::`.
#
# WHY ITS OWN LANE AND NOT x86-wc. Arming aether on x86-wc moved that lane's knob set (`aether` implies `selfdiag`;
# TEXTSCALE2's aether leg spawns instead of `skip(no-aether-knob)`) under ~1000 lines measured without it, and until
# B1004 every page load with no icon printed `:: AETHER: favicon -> FAIL reason=none ::`, which mbench's default
# `-> FAIL` forbid reds in every spec (user-aether main.rs `favicon` now says SKIP for "no icon declared").
#
# THE WALL. 300 = x86-wc's 240 + the drive's worst case by the code, rounded: WAIT_MS 20 s for the page report +
# 13 steps x STEP_MS 3 s = 59 s (plus <= 500 ms per push into a full ring). Measured on metal (f36-boot3) the whole
# drive took ~5 s; NO TCG capture of it exists yet, hence UNAOS_QEMU_FULL=1 (AETHERLANE-TIMING owed: restate the
# first TCG capture's report_ms and step tails here, then drop QEMU_FULL).
#
# NAMED RISKS on the first capture, each red through a named line, never silent: (i) under TCG a 3 s STEP_MS can miss
# a layout-heavy step (url / find) -> AETHERAPP FAIL; (ii) `:: AETHER: net … -> FAIL` if the https step's fetch fails
# inside the ~50 ms before `bg_kill` (metal f36: the kill won; AETHERLANE-NET owed); (iii) TEXTSCALE2 `aether=bad` on
# this wc lane; (iv) selfdiag's fixtures, which this lane is the first QEMU wc lane to compile.
#
# RUN-BY: knobleg — UNAOS_WC=1 UNAOS_AETHER=1 UNAOS_QEMU_FULL=1 ./arroyo test 300 (arroyo names this file in code: X86_AETHER_SPEC)

# --- the kernel PDF face (B999): the program opened the fixture and page 1 drew -----------------------------------
REQUIRE :: AETHER: pdf -> PASS pages=2 page=1/2 dpi=
REQUIRE :: AETHERPDF: tail=.* -> PASS ::
FORBID :: AETHERPDF: .* -> (FAIL|SKIP) ::

# --- SR109 restated: the drive's verdict (M3 + the chrome) -------------------------------------------------------
REQUIRE :: AETHERAPP: image=/apps/AETHER\.ELF window=elf .* tab=1 url=1 back=1 find=[1-9]\d* -> PASS ::
FORBID :: AETHERAPP: .* -> (FAIL|SKIP) ::

# --- AETHERELFPANELSCROLL (LEDGER SR9729): a wheel over an overflow panel scrolls the panel, then the page ---------
REQUIRE :: AETHER: wheel -> PASS panel=60 page=0 ink=
REQUIRE :: AETHERPANEL: w1=.* -> PASS ::
FORBID :: AETHERPANEL: .* -> (FAIL|SKIP) ::

# --- AETHERELFFIXEDSTICKY (LEDGER SR9728): AETHER.ELF places position: fixed and sticky boxes ----------------------
# user-aether main.rs `fixed_selftest`, once per start after the page report: a const page painted at scroll 0 and 400 —
# the fixed box at row 10 both times, the flow box moved by 400, the sticky box at its flow row then held at 0, and the
# hit test inside the fixed and the sticky text at scroll 400. A FAIL is red through mbench's default `-> FAIL` forbid.
REQUIRE :: AETHER: fixed -> PASS fixed=10/10 flow=900/500 sticky=300/0 hit=11 ::

# --- KERNELRADIUSTWIN (LEDGER SR9679): the kernel painter's elliptical corner -------------------------------------
# AETHER.ELF paints `border-radius: 40px / 10px` on a 120x80 box at start (user-aether main.rs `radius_witness`) through
# layout_core::boxpaint, the host's painter. The three numbers are layout_core tests/radius_calc.rs
# `kernel_radius_twin_witness_box`'s: a 40px circle gives row0_x=31 col0_y=31 covered=8340, the old square road 0 0 9600.
REQUIRE :: AETHER: radius -> PASS rx=40 ry=10 row0_x=23 col0_y=8 covered=9324 ::
FORBID :: AETHER: radius -> FAIL

# --- AETHERJUSTIFYELF (LEDGER SR9682): text-align: justify on this ring (the kernel-side twin of SR1057 / SR1156) -----
# user-aether main.rs `justify_witness` lays out and PAINTS one page of three fixed justified paragraphs (190px, 16px; plain,
# inside <u>, and with a find match "bbbb cc") with the window's own calls, then reads line 1 of each off the canvas
# (`justify_paint`): six ink runs split by >= 4 blank columns, the rightmost ink column within [box_r-3, box_r+1], no blank
# column in the underline row between its first and last ink, no gap in the find highlight from "bbbb" to "cc"; upper
# bounds: the underline ends within the box and the glyphs' ink + 1 (ul-over), the find highlight within the ink of "cc"
# + 1 and left of "dddd" (find-over); a fourth paragraph NOT justified with letter-spacing:2px ("bbbbb", a whole-fragment
# find mark) must end its highlight within [ink-3, ink+1] of its glyphs (plain-mark; plain= and plain_ink= print it). The
# FORBID on the FAIL prefix covers every reason, the three new ones included. The layout
# line (second clause, the same `#j`): line 1's right edge within 0.51 px of the box, word k at an integral x within 0.51 px
# of natural_k + k * (box - natural) / gaps, line 2 at 0 unstretched; spread is printed (< 2.04 by those bounds).
REQUIRE :: AETHER: justify -> PASS lines=2 right=\d+\.\d\d box=\d+\.\d\d gaps=[1-9]\d* gap=[1-9]\d*\.\d\d spread=[01]\.\d\d last_gaps=\d+ last_max=0\.0[0-4] each=\d
FORBID :: AETHER: justify -> FAIL
REQUIRE :: AETHER: justify-paint -> PASS runs=6/6 ink_r=\d+ box_r=\d+ ul_holes=0 ul=\d+\.\.\d+ find_holes=0 find=\d+\.\.\d+ plain=\d+\.\.\d+ plain_ink=\d+ ::
FORBID :: AETHER: justify-paint -> FAIL

# --- AETHERFACES (LEDGER SR10252): the faces come from ONE role table, and the family list picks the role -----------
# Every AETHER.ELF start names the faces it loaded from font_core's ONE role table (`font_core::ui::FACES`): the three
# vendored UI faces first, in table order (the optional Noto script faces may follow; the builder stages them from the
# build host when it has them, R85 item 12). Then `families_witness` (user-aether main.rs) lays out six 16px paragraphs
# of one string with font-family serif / sans-serif / monospace / 'Times New Roman' / Arial / 'Courier New' through the
# window's own road (layout_core -> font_core's ONE generic-family table) and prints, per probe, the role ASKED, the
# role and face that DREW it and the laid-out advance: asked roles are pinned (the table), sans and mono faces are pinned
# (the vendored set), the serif probe's drawn face is NOT pinned (no serif face is vendored today, so it draws the
# stand-in; the arc that vendors one changes nothing here). Its own FAIL names every failing clause.
REQUIRE :: AETHER: start src=\S+ bytes=\d+ font=inter font_kib=\d+ faces=\d+ face_names=inter\+jetbrains-mono\+noto-sans
REQUIRE :: AETHER: families -> PASS str=Hamburgefonstiv px=16 serif=serif:\w+:[\w-]+:\d+\.\d\d sans-serif=sans:sans:inter:\d+\.\d\d monospace=mono:mono:jetbrains-mono:\d+\.\d\d serif_face=\S+ ::
REQUIRE :: AETHER: families-named -> PASS times=serif:\w+:[\w-]+:\d+\.\d\d arial=sans:sans:inter:\d+\.\d\d courier=mono:mono:jetbrains-mono:\d+\.\d\d ::
FORBID :: AETHER: families(-named)? -> FAIL
