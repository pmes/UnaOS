# BLKBUSY (LEDGER SR10274) — executor notes

Branch `exec-blockbusy`; the first build ends at b4a42149a, the review's fixes (C1-C3, C5's comment) at bf44ad188, the last code commit. `DESIGN-R2.md` here is the design as measured; the ten conditions of
MEASURE-R2 override it where they differ. No metal run.

## Runs
Lane x86: `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`. Lane aarch64: `./arroyo test-arm 300` with `UNAOS_FATIMG` set to a FAT stick.

| Run | Commit | Result | Excerpt |
|---|---|---|---|
| x86 lane | b4a42149a | BLKBUSY-FX PASS, census PASS, FATREPLACE PASS; lane rc=1 on other red lines (below) | `x86-green-b4a42149a-excerpt.log` |
| x86 lane after the review's fixes, fresh stick image | bf44ad188 | BLKBUSY-FX PASS, census PASS, FATREPLACE PASS; lane rc=1 on other red lines (below) | `x86-green-bf44ad188-excerpt.log` |
| go-red 1, `busy_park` answers NotMine at once | 4ec4747af | red: R and W FAIL `res=-11 waited_ms=0`; P, X1, X2 FAIL too | `gored1-4ec4747af-excerpt.log` |
| go-red 2, Busy folded to Io in `read_sectors` / `write_sectors` | 4ec4747af | STAYED GREEN: no leg reached the run funnels | `gored2-first-4ec4747af-excerpt.log` |
| go-red 2 again, after leg A gained the run checks | b4a42149a | red: A FAIL `run_read=io run_write=io` | `gored2-b4a42149a-excerpt.log` |
| go-red 3, the two `reap_killed` calls removed | b4a42149a | red: X2 FAIL `vol_lock=false(8000ms) slot_named=true` | `gored3-b4a42149a-excerpt.log` |
| aarch64 virt | b4a42149a | leg A ok, BLKBUSY-FX PASS, census `skip (no park)`; FATREPLACE FAIL (below), lane rc=1 | `arm-virt-b4a42149a-excerpt.log` |

- The x86 lane also ran at 4ec4747af (all legs ok). b4a42149a changes only the fixture's leg A.
- Go-red 1 ran at 4ec4747af only. From there to b4a42149a only the fixture's leg A changed. A run at the tip is OWED (QUEUE
  BLKBUSYGORED1). CORRECTION: this file first said `test-fat` could not build its image without `sfdisk`. That was wrong:
  `scripts/make-fat-img.sh` asks for `sfdisk` on every layout except `sf`, the one this lane uses. What failed was `./arroyo fat-img`,
  which builds all the layouts.
- Type-checks after C1-C3, at 70c2a9acd (bf44ad188 adds only comment lines), rc=0 each (warnings): x86 metal desktop set 140, x86
  default 95, x86 with witness 100, aarch64 baremetal 122, the same with witness 143. Ring 3 as above, rc=0. The metal set is
  `scripts/image-line.env` run through arroyo's own feature map (it has `wc` and `unafs`, so `splitwrite` compiles):
  `witness,selfhost,wcg-paygo,wcdvalve,logts,ehcihid,kbdwit,smc,sdw,sdhcblk,bt,btc,a2dp,tickless,login,installdemo,smolnet,wifi,wifi2,wifi3,wifi4,wifi9,wifi10,nvidia-kepler,nvidia-kepler-takeover,noaspm,nvidia-kepler-ce,wc,nvidia-kepler-vblank,deadman,linuxabi,busreg,lumen,stria,netring3,selfdiag,lidsleep,videoplayer,intel-ivb,unaos_ivb,gen7,gen7r8,gen7blit,gen7r9,gmux_igd,beam,quarry,facet,sdwrite,ftdirx,usbnet,ahci,ahci-write,unafs,ahciroot,hda,hda-tone,uvc,ioapic`.
  No earlier type-check or lane of this branch had `wc` or `unafs`. C1's code has compiled; it has not run.
- What leg K shows: a spent bound answers -EAGAIN, a busy `stat` is not taken for a missing file, and the old bytes stay. It is
  refused at that `stat`, before the swap and before any multi-sector run, so go-red 2 cannot turn it red (DESIGN-R2 expected it
  to). Leg P covers the swap's busy answer; leg A covers the run funnels.
- Type-checks at b4a42149a, rc=0 each (warnings): x86 default set 95, x86 with witness 100, aarch64 baremetal 122, the same with
  witness 143. Ring 3, rc=0: user-lumen (x86, aarch64), user-una (x86), user-midden (x86).

## Red lines that are not BLKBUSY's
- x86 lane: HELPVERB, TESTF, TSTE vfsroute.refuse, VERDICTS, X86BIND and zeolite are also red in FATREPLACE's r18 lane. SERWIRE was
  red at b4a42149a and bf44ad188 but not at 4ec4747af; r18 had SERIALTX, another serial-timing line. Cause not looked into.
- aarch64 lane: FATREPLACE FAIL with `stagechoice=false` and `stalewriters=bad`. This was that fixture's first run on aarch64. The
  stick was the x86 go-red 3 image with BLKBUSY.TXT removed, and it still held FATREPLACE's own scratch directories (FRSCH, FRSTW), which
  both failing legs expect to be new. The review traced both legs by reading and agrees. Not run on a fresh stick: OWED
  at the tip and at 7b3ecf991 (QUEUE FATREPLACEARMFRESH). The fault tally also differs from x86 (`replaced=27 kept=21 unsure=4`
  against `33 / 16 / 3`, `mixed=0` in both), unexplained.

## Departures from the design and the conditions
1. `busy_park` returns `Slept / Stop / NotMine`, not a bool: the RMW wrapper has to tell "told to stop" from "not a parker".
2. `park_release_dead(tid, vol_freed)` takes the volume-slot count so both counts land in one counter (condition 2 names one argument).
3. The census adds `released=` and `declined=`; the refuse line adds ` released=` once the reap backstop has given a slot back.
4. `why=inelig` is said only when an in-scope caller finally gives up, not on refusals inside an RMW that is tried again.
5. A busy `stat` in PATH_W_TRUNC and in `put_file` (both arches) is answered busy; it used to read as "no such file".
6. The prefs re-read wait is a 50 ms spin on `arch::ms` on aarch64, and on x86 with the preempt-off count held (condition 5 names
   `sleep_ms` / `yield_now`). It cannot hang where the timer is not live.
7. Leg X runs twice: X1 through the kill probe, X2 with the probe skipped once, so the green run also uses the reap backstop. The
   contender takes the FAT volume slot itself before the call, because PATH_W_TRUNC's first device access is a `stat` that holds no slot.
8. Leg P forces the bound to 0, because the injected Busy is one-shot and a retry would succeed.
9. Leg A runs on every arch. It also checks `read_sectors` / `write_sectors` directly (go-red 2 stayed green without that).
10. The fixture lives at the tail of `fs/fat/replace.rs` and is registered in `fat::probe_once` beside `replace`.

## Not run
Any metal; the whole `./arroyo check`; anything on a UnaFS root (C1's hold); lumen's fallback scan on a refusing disk; prefs' refused-listing and re-read paths, the `vein_ring3` EAGAIN retry and lumen's words (type-checked
only); a full 16-slot scope table; a leaked swap; the `rmw` and `vol` park sites with real contention.
