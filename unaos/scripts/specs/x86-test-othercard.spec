# x86-test-othercard.spec — x86-test.spec for a lane whose SD card is NOT the system's disk (CARDPIN, LEDGER SR10684).
#   Run: `./arroyo test` with `UNAOS_LOGIN` (arroyo picks it: a `login` image asks which disk is the system's, and the lanes
#        start from the stick or the SATA disk, never from the card). Lanes that name their own spec keep it.
#
# Since SR10495 the kernel writes its own record only on the system's disk, so here the permit is refused: `armed=0`, no
# sector written, and the reason said. Everything else is x86-test.spec's, line for line: change both together.
#
# Capture lines (r41 native and login):
#   :: SDHC4C: reserve NAME=UNALOG.BIN permit=UNARMED (this card is not the system's disk, so the kernel's own record is not written to it (SR10495)) — the card stays READ-ONLY (…) ::
#   :: SDHC4C: tally fat-mutations-on-sdhc=0 permits=0 refusals=0 sectors=0 armed=0 posture=rw permits-by-posture=0 expected-mutations=0 ::
COMPLETE :: zeolite: metrics .*queries seen, .*blocked \(sinkholed\), .*forwarded upstream ::
REQUIRE :: SDHCPOST: posture (sdw-ro=0 wp-pin=enabled write-path=live -> sdhc=rw reason=none|sdw-ro=1 wp-pin=unread write-path=unread -> sdhc=ro reason=opt-out)
REQUIRE :: SDHCBLK: FAT mounted READ-(WRITE|ONLY) on the internal SD card
REQUIRE :: SDHC4C: reserve NAME=UNALOG.BIN permit=UNARMED \(this card is not the system's disk, so the kernel's own record is not written to it \(SR10495\)\)
REQUIRE :: SDHC4C: tally fat-mutations-on-sdhc=0 permits=0 refusals=0 (sectors=0 armed=0 posture=rw|cmd24=0 armed=0 ::)
FORBID :: SDHC4C: reserve .* permit=ARMED
FORBID :: SDHC4C: tally .* armed=1
FORBID :: SDHCPOST: posture sdw-ro=0 wp-pin=enabled write-path=live -> sdhc=ro
FORBID :: ACCTBUSY: .* -> FAIL
REQUIRE :: FRAMES: src=uefi .* -> PASS ::
