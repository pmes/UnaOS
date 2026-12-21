# BLKBUSY (LEDGER SR10274) — executor notes

Branch `exec-blockbusy`, last code commit b4a42149a. `DESIGN-R2.md` here is the design as measured; the ten conditions of
MEASURE-R2 override it where they differ. No metal run.

## Runs
Lane x86: `UNAOS_QEMU_FULL=1 ./arroyo test-fat sf 300`. Lane aarch64: `./arroyo test-arm 300` with `UNAOS_FATIMG` set to a FAT stick.

| Run | Commit | Result | Excerpt |
|---|---|---|---|
| x86 lane | b4a42149a | BLKBUSY-FX PASS, census PASS, FATREPLACE PASS; lane rc=1 on other red lines (below) | `x86-green-b4a42149a-excerpt.log` |
| go-red 1, `busy_park` answers NotMine at once | 4ec4747af | red: R and W FAIL `res=-11 waited_ms=0`; P, X1, X2 FAIL too | `gored1-4ec4747af-excerpt.log` |
| go-red 2, Busy folded to Io in `read_sectors` / `write_sectors` | 4ec4747af | STAYED GREEN: no leg reached the run funnels | `gored2-first-4ec4747af-excerpt.log` |
| go-red 2 again, after leg A gained the run checks | b4a42149a | red: A FAIL `run_read=io run_write=io` | `gored2-b4a42149a-excerpt.log` |
| go-red 3, the two `reap_killed` calls removed | b4a42149a | red: X2 FAIL `vol_lock=false(8000ms) slot_named=true` | `gored3-b4a42149a-excerpt.log` |
| aarch64 virt | b4a42149a | leg A ok, BLKBUSY-FX PASS, census `skip (no park)`; FATREPLACE FAIL (below), lane rc=1 | `arm-virt-b4a42149a-excerpt.log` |

- The x86 lane also ran at 4ec4747af (all legs ok). b4a42149a changes only the fixture's leg A.
- Go-red 1 was not run again at b4a42149a: `sfdisk` had gone from the bench environment, so `test-fat` could not build its image.
- Type-checks at b4a42149a, rc=0 each (warnings): x86 default set 95, x86 with witness 100, aarch64 baremetal 122, the same with
  witness 143. Ring 3, rc=0: user-lumen (x86, aarch64), user-una (x86), user-midden (x86).

## Red lines that are not BLKBUSY's
- x86 lane: HELPVERB, TESTF, TSTE vfsroute.refuse, VERDICTS, X86BIND and zeolite are also red in FATREPLACE's r18 lane. SERWIRE was
  red at b4a42149a but not at 4ec4747af; r18 had SERIALTX, another serial-timing line. Cause not looked into.
- aarch64 lane: FATREPLACE FAIL with `stagechoice=false` and `stalewriters=bad`. This was that fixture's first run on aarch64. The
  stick was the x86 go-red 3 image with BLKBUSY.TXT removed, and it still held FATREPLACE's own scratch directories (FRSCH, FRSTW), which
  both failing legs expect to be new. That is the likely cause; it was not tested on a fresh stick. OWED.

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
Any metal; the whole `./arroyo check`; prefs' refused-listing and re-read paths, the `vein_ring3` EAGAIN retry and lumen's words (type-checked
only); a full 16-slot scope table; a leaked swap; the `rmw` and `vol` park sites with real contention.
