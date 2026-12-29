# STRIAUNITEDK (SR10259): the QEMU lane, base 30b243bcb and tip 87f80afbb

Lane: `UNAOS_WC=1 UNAOS_VIDEO=1 UNAOS_QUARRY=1 UNAOS_KEPLER=1 UNAOS_KEPLER_TAKEOVER=1 UNAOS_QEMU_FULL=1 ./arroyo test 480`,
`CARGO_BUILD_JOBS=4`, each in a clean detached worktree at its sha, base then tip, one QEMU of this arc at a time. This is run 2
(2026-12-03, after the machine's out-of-memory reboot). Run 1 (2026-12-02, base 22:33, tip 22:55) had also completed (sidecars
`completion=complete`) and showed the same nleplan lines; its logs are kept in scratch only. Serial read with awk.

## sidecars (serial.log.run, run 2)

```
base:
mode=full
completion_at=-
grace=20
wall=480.6
cap=480
spec=/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/base-wt/unaos/scripts/specs/x86-test.spec
sha=30b243bc
label=test
completion=complete
complete_line=5902
artifact=/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/base-wt/unaos/target/x86_64_esp
log_bytes=741168
log_sha256=f70c6aa03292ef9aabd8322a630ee971ec8765d5ad2f58c31cb82cc360614c56
tip:
mode=full
completion_at=-
grace=20
wall=480.6
cap=480
spec=/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/tip-wt/unaos/scripts/specs/x86-test.spec
sha=87f80afb
label=test
completion=complete
complete_line=8824
artifact=/home/pmes/src/github.com/pmes/exec/scratch/striaunitedk/tip-wt/unaos/target/x86_64_esp
log_bytes=996576
log_sha256=4b2e7e63b5cb9c0efa8b308e99880b25fea2c5349187b939b6afaf936b2666ad
```

## banner (both runs' arroyo output)

⚡ kernel features: witness,ehcihid,kbdwit,sdw,sdhcblk,tests-at-boot,census,smolnet,nvidia-kepler,nvidia-kepler-takeover,wc,videoplayer,quarry,sdwrite

## tip capture: tests nleplan (`awk 'index($0,"[nleplan]")||index($0,"NLEPLAN")||index($0,":: NLE:")||index($0,"[nle] ")'`, line numbers)

The tip capture holds two boots (10,117 lines; the second from line 3893). Both boots ran the fixture and both PASS: the first
wrote the EDL at `/`, the second at `/home`.

```
981: :: NLE: reason=fixture-write (neither /home nor / took the reels) -> SKIP ::
983: [tests] hold nleplan at=3229ms :: ROOTHOLD: the fixture reads the root volume and runs on the root pass's verdict ::
1718: [tests] release n=7 verdict=bound at=7404ms held=nleplan,attr,volumes,testf,rootdisk,bootfat,bootfatseam :: ROOTHOLD: the root pass has its verdict; the fixtures that read the root run now ::
1745: [nleplan] open path=/NLEPLAN.EDL tb=1001/30000 band=640x96
1746: [nle] edit roll-tool not applied (help hidden)
1747: [nleplan] route help=shown key=r dismissed=1 roll_tool=0
1750: [nle] drag press move at=1 track=0 clip=0
1751: [nle] drag click at=1 selected=1
1759: [nle] edit mark at=1 clips=2 undo=1 saved=305
1760: [nleplan] seek click at=1 ms=33 back=1 key=m marker_at_1=1
1761: [nle] shuttle shuttle+ rate=2x at_ms=33 play=1
1762: [nle] shuttle shuttle+ rate=4x at_ms=33 play=1
1763: [nle] shuttle shuttle+ rate=8x at_ms=33 play=1
1764: [nle] shuttle shuttle+ unchanged rate=8x
1765: [nleplan] shuttle l x4 rate=8x max=8x
1766: [nle] drag press scrub at=10 track=0 clip=0
1767: [nle] drag scrub step at=20 ms=667
1768: [nle] drag scrub to=20
1769: [nleplan] scrub press=10 move=20 step_ms=667 release_ms=667 want_ms=667
1770: [nle] drag point removed at=20 undo=2 saved=288
1771: [nleplan] point removed saved=1 restart_ms=667 want_ms=667 points=1:1
1772: :: NLEPLAN: route=1 seek=1 shuttle=1 scrub=1 point=1 -> PASS ::
3893: :: NLE: reason=fixture-write (neither /home nor / took the reels) -> SKIP ::
3895: [tests] hold nleplan at=3391ms :: ROOTHOLD: the fixture reads the root volume and runs on the root pass's verdict ::
4662: [tests] release n=7 verdict=bound at=7430ms held=nleplan,attr,volumes,testf,rootdisk,bootfat,bootfatseam :: ROOTHOLD: the root pass has its verdict; the fixtures that read the root run now ::
4669: [nleplan] open path=/home/NLEPLAN.EDL tb=1001/30000 band=640x96
4670: [nle] edit roll-tool not applied (help hidden)
4671: [nleplan] route help=shown key=r dismissed=1 roll_tool=0
4673: [nle] drag press move at=1 track=0 clip=0
4674: [nle] drag click at=1 selected=1
4675: [nle] edit mark at=1 clips=2 undo=1 saved=305
4676: [nleplan] seek click at=1 ms=33 back=1 key=m marker_at_1=1
4677: [nle] shuttle shuttle+ rate=2x at_ms=33 play=1
4678: [nle] shuttle shuttle+ rate=4x at_ms=33 play=1
4679: [nle] shuttle shuttle+ rate=8x at_ms=33 play=1
4680: [nle] shuttle shuttle+ unchanged rate=8x
4681: [nleplan] shuttle l x4 rate=8x max=8x
4682: [nle] drag press scrub at=10 track=0 clip=0
4683: [nle] drag scrub step at=20 ms=667
4684: [nle] drag scrub to=20
4685: [nleplan] scrub press=10 move=20 step_ms=667 release_ms=667 want_ms=667
4686: [nle] drag point removed at=20 undo=2 saved=288
4687: [nleplan] point removed saved=1 restart_ms=667 want_ms=667 points=1:1
4688: :: NLEPLAN: route=1 seek=1 shuttle=1 scrub=1 point=1 -> PASS ::
```

## base capture: the same awk

```
981: :: NLE: reason=fixture-write (neither /home nor / took the reels) -> SKIP ::
1707: [tests] release n=6 verdict=bound at=6773ms held=attr,volumes,testf,rootdisk,bootfat,bootfatseam :: ROOTHOLD: the root pass has its verdict; the fixtures that read the root run now ::
```

`tests nle` (the older fixture) still SKIPs on both (`reason=fixture-write`): it is registered before the root volume exists
(QUEUE NLE-FIXTURE-ROOT, player.rs:977, guarded).

## the artifact (`LC_ALL=C grep -a -o -F <s> target/x86_64-unaos/release/unaos-kernel | wc -l`, each run's worktree)

| string | base | tip |
|---|---|---|
| `[nleplan] route help=shown` | 0 | 1 |
| `:: NLEPLAN: route=` | 0 | 1 |
| `[nle] drag scrub step at=` | 0 | 1 |
| `[nle] edit help shown=` | 1 | 1 |
| `drag point removed at=` | 1 | 1 |
| `[nle] drag click at=` | 1 | 1 |
| `[nle] fixture keys path=` | 2 | 2 |

## rc=1 on both runs: the FAIL families

`awk 'index($0,"FAIL")'` then the `:: NAME:` token, sorted unique: base 25, tip 25. diff base -> tip:

```
5a6
> :: DIMIDLE:
25d25
< :: ZOOM:
```

None of these is the Player or vplay. The set moves between runs of the SAME sha: base run 1 against base run 2 differs by
DOCK, LOGINRENDER, STARFIELD, WINX-2 (run 1 only) and ZOOM (run 2 only). The box was shared with three other jobs' builds and QEMUs.
