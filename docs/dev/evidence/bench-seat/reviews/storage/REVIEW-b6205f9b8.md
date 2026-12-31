# REVIEW exec-storage at b6205f9b8 (23 commits since 63922b7f0)

Every finding is READ. Nothing was built, booted or tested for this review. Where a run is named, it is the author's and
its log was read. Two mechanical comparisons were made on `git show` output: the patch check on `xhci/mod.rs`, and the
sha256 of the six deleted logs. Paths are under `unaos/crates/kernel/src/` unless they start with `docs/`.

Counts: HIGH 0, MEDIUM 6, LOW 14.

## The two answers

**Merge into the boot tree: YES.** The reason for the last refusal (the SERR clear after the wait for ready) is gone.
Nothing found is worse than the base 63922b7f0, apart from one accepted cost: an overwrite past its last safe moment has
no total bound (M3).

**Boot and install on a real AHCI laptop with nothing to lose on it: YES, with these warnings.**

1. The port reset has never run on a real controller, and QEMU cannot show the case that was wrong. Photograph every
   `[ahci]` line. "closed until restart" means restart, not repair.
2. If the internal disk is not listed, restart once before concluding anything (M2).
3. If the install ends with "The disk did not confirm that it saved everything", do not start from that disk. On the
   beside road the second try will probably be refused: delete the two new partitions first (M1).
4. "Beside" writes the disk's partition tables. If that fails half way on a sick disk, the other system's table may not
   come back, whatever the message says (L1). The owner has said that system may be lost.
5. A save on a sick disk can take minutes, with no progress and no way to cancel (M3). Do not cut the power early.
6. Do not pull a stick during a transfer. After Eject says "may still be saving", wait. The pull path has not run in any lane.
7. Do not type `tests disksick` or `tests diskslow` on the installed laptop: they reset the real disk and lose saves on purpose.

## MEDIUM

**M1. "Run the install again" is refused on the beside road.** `install/selfinstall.rs:348` (the words), `:1340-1341`,
`:1390`, `:1422`. Once the table is written (`:1392`) nothing takes the two entries out again. A second
`--write --beside` then meets either `unafs_present` ("beside-present") or free space already taken by the first try.
This is the road the owner plans. The refusal is safe; the sentence is wrong. At `:1390` (begin failed, no table written)
a rerun is possible.
Cure: on the beside road say "remove the two partitions UNAOS-ESP and UNAOS-UNAFS, then run the install again". Better,
later: take back entries that carry our two GUIDs when the ESP head is empty.

**M2. A disk that is not ready at bring-up is left out for the whole boot.** `drivers/ahci.rs:935-1065`, budgets `:194`,
`:465`, `:1007-1011`. The first IDENTIFY gets about 1 s, the wait for BSY 500 ms, with no reset and no second try. An SSD
that the firmware has already used will normally be ready; a spinning disk, or one the firmware left alone, may not be.
Older than this branch.
Cure: one later second try for a port that has a link but gave no IDENTIFY.

**M3. An overwrite past its last safe moment has no total bound.** `drivers/diskcmd.rs:187`, `:193-195`; `fs/vfs.rs:4699`.
After `must_finish` each command has its own bound (15 s; 5 s for a while after a miss), and nothing bounds the sum. The
author's 363 s was a 20 KB file at 3 s per command, about 120 commands. By the same count 15 s per command is about 30
minutes, and larger files take longer. It is not a spin, and it ends at the first error.
- Can the person get out? No: no cancel, and nothing on screen says that it is still working.
- Does it hold what others need? On UnaFS nothing is held between commands, so the drawing task gets its refusal in about
  0.1 s (author's measurement). On FAT the volume lock is held for the whole overwrite; others there get "busy" after a
  bounded wait. A masked system call keeps its core for one command's bound at a time.
Finishing is the right choice: stopping there loses the old file.
Cure: one notice after about 20 s ("Still saving. Do not turn the computer off."). No new time limit.

**M4. A healthy flush longer than 12 s costs a reset.** `drivers/diskcmd.rs:91`, `:330`. ATA allows a flush to take longer
than that. A hard disk with a full cache can reach it. The driver then resets a well disk, counts a loss, and the save, or
the whole install, fails at its end. Near the end of a save the same flush may have only a few seconds (`save_left()` in
`:330`). Safe direction, wrong result.
Cure: 30 s for a flush, and at least `T_READY_MS`-sized time for the installer's; do not shorten a flush by `save_left()`.

**M5. Three paths still take the root's lock masked and without a bound.** `fs/unafs.rs:1243-1244` (`force_remount`),
`:3308-3309` (`lockowner_release`), `:5204-5209` (`prebind_now`). Each waits first, then calls `lock()` with interrupts
off; another task can take the lock between the two. The drawing task can run `prebind_now`: the picture and that core
then stand still until the holder ends, up to one command's bound on a sick disk. Queued by the author as ROOTLOCKSPIN.
Cure: the `try_lock` loop of `kb_bind_root` (`:4060-4082`) in all three, `prebind_now` first.

**M6. A disk that answers resets but never a command is never closed.** `drivers/ahci.rs:1338-1340`, strikes at `:1327-1331`.
Every command then costs 5 to 15 s for as long as the machine is on. A closed disk would be honest sooner. A slow but well
disk must not be closed, so the old rule was not right either.
Cure: close after N commands in a row (say 8) given up with no command answered in between.

## LOW

- **L1.** `install/gpt.rs:376-383`, `install/selfinstall.rs:1393-1394`: the put-back of the table ignores its own errors,
  but the message says "the table was put back as it was read and nothing else was written". On a disk that has stopped
  obeying that may be false. (The emptied ESP head was also written, in free space.) Cure: read back, and say which.
- **L2.** `install/selfinstall.rs:346-352`, `:590`, `docs/dev/LEDGER.md` SR10861: "a failed install leaves a disk that does not start"
  is too strong. See the exit table below. The words shown to a person ("Do not start from it") are right.
- **L3.** `install/selfinstall.rs:376`: the ESP head, the last write, is not read back; every other ESP file is. Cure: read
  8 sectors and compare.
- **L4.** `fs/vfs.rs:4794-4800`: `swap_in` on FAT removes the old name and then renames, with no `save_over` check and no
  `must_finish`. If the save's time ends between the two, only `<name>.new` is left, whole. Cure: the two lines of `:4696-4699`.
- **L5.** `drivers/ahci.rs:633-647`: if the first call ended at "no link" and the next one comes after the 31 s, SERR is
  cleared and the wait for ready has 0 ms left: a strike against a well disk. It takes three in a row to close. Cure: at
  least 1 s for the wait that follows the SERR clear.
- **L6.** `drivers/diskcmd.rs:193-200`: a well but slow disk with many pauses in one large save can use up the 20 s.
- **L7.** `video/renderwedge.rs:202-242`: the drawing task gives up on the root after 100 ms. Accepted cost; the caller must ask again.
- **L8.** `install/selfinstall.rs:595`, `:607`: two `.expect("plan carries an ESP")`. No device can trigger them; the house rule still says no.
- **L9.** `drivers/xhci/mod.rs:9076`, `:9084`, `:9108`: three unwraps left in the chained-read experiment (declared by the author).
- **L10.** `drivers/xhci/mod.rs:8942-8944`: the comment says `run_bot_stage` can fail only with Timeout. Since diff 1 it can also
  answer NoDevice. Guarded file: correct it with the next approved change.
- **L11.** `drivers/xhci/mod.rs:13176-13250`: the first read of LBA 0 looks at the status only, not at the residue.
- **L12.** `docs/dev/QUEUE.md`, EJECTUSBROOT: the last sentence ("The test measures the window, not a loss...") appears to belong to SINKDRAINWINDOW.
- **L13.** The fourth round's raw logs are only in `exec/scratch`, not in git. A reader of the repository cannot check them.
- **L14.** `install/selfinstall.rs:1389-1391`: when the beside install fails at its first step, no serial line says so. Cure: a `-> FAIL ::` line there.

## The eight questions

**1. AHCI reset (`drivers/ahci.rs:614-683`).** Order: ST off, wait CR (500 ms), FRE on, COMRESET 2 ms, wait for the link,
clear SERR, clear IS, wait CR, wait BSY/DRQ, signature, start, IDENTIFY, compare size and serial. That is the order of the
base. Every wait is bounded: about 3 s per call, 31 s for the drive across calls, 4 s for the IDENTIFY. No lock is held
over I/O. The root stays writable during a reset, because an unsent command is Busy, and Busy is not a write failure. Only
resets that used up the drive's own time are strikes, and any answer clears them, so a slow healthy disk is not closed.

**2. Deadlines.** See M3 and M4.

**3. xhci/mod.rs.** See its own section.

**4. Installer exits.**

| Exit | On the disk | Can it start? |
|---|---|---|
| begin fails (`:596`, `:1389`) | only the ESP head touched | an earlier, whole install perhaps |
| table fails (`:601`, `:1392`) | ESP head empty; beside: table put back, unchecked (L1) | not ours |
| ESP copy fails (`:628`, `:1401`) | head held back | no |
| UnaFS copy or check fails (`:643`, `:1419`) | head held back | no |
| first flush of finish fails (`:373`) | head never written | no |
| head write or second flush fails (`:376-381`) | head emptied if the disk still obeys | perhaps, but the rest was already acknowledged by the first flush |

No path found leaves a disk that both starts and is partly written, unless the drive lies about its flush. The author's
BOOTLAST run is on a disk in memory; no install has been run on an AHCI disk whose flush failed.

**5. Lock paths.** Old `:1242` is now `:1243-1244`, NOT CURED. Old `:3306` is `:3308-3309`, NOT CURED. Old `:4053` is
`kb_bind_root` `:4060-4082`, CURED. Old `:5179` is `:5204-5209`, NOT CURED. Old `vfs.rs:4693-4704` is `:4696-4701`, CURED.
`kb_bind_root` has never run against a held mount. By reading it is right: on the drawing task it gives up after a bounded
wait, puts the earlier key back and answers Busy; its caller parks the key in `KB_PENDING` again (`:4021-4025`). Worst
case: unlock says busy once.

**6. The author's open items.**

| Item | Likely cause | Reason not to boot? |
|---|---|---|
| Early AHCI boot `fat=FAIL` | The fixture: its "busy" half ran once and missed when the other task was already done (`drivers/diskslow.rs:282-300`, repeated since 126090111). Eight later green boots by the author's count. The cause is not shown by a run. | No |
| `ejectsaid` fails 2 of 3 on USB boot | In the log the first Eject says `flushed=2`: the mount had cleared the clean mark, so something had written to the stick before the test, and "nothing written" was not true. Who wrote was not found. `unread_mark=FAIL` in the same run is not explained. The answer given is the careful one. | No |
| `tests unplug` skips in every lane | AHCI and USB boot: it runs before the stick is mounted. NVMe: its folder cannot be made on the stick (`Unsupported`). So H1 and the pull path have not been run. | No, but see warning 6 |

**7. Deleted logs.** The six files at 63922b7f0 have the same sha256 as the copies in `exec/scratch/storage/rawlogs/`. No
path in the tree points at a deleted file. Names remain, as history: `tests.txt` (its line 3 says where the logs went),
LEDGER SR10849 ("ask-diffs-ahci") and `docs/dev/QUEUE.md:816` ("red-lows-ahci", with no word on where it is).

**8. House rules.** No new device-triggerable panic, unwrap or index was found. No unbounded loop apart from the lock waits
of M5; M3 is bounded per command. Claim words: "confirmed" in the new code means the disk's own answer. Commit messages the
tree does not bear out:
- 95e7d4309, "Ran: type-check x86_64": false, corrected in the message of fc3b12488.
- 837e74390, "nobody spins masked on the root's lock": three paths still can (M5). LEDGER says so.
- 7c0c59d85, "leaves a disk that does not start": too strong (L2).
- 841831b6c moved the SERR clear without saying so; admitted in 834d56920.

## Earlier findings (REVIEW-dd5ff79b2.md)

| # | Finding | Now |
|---|---|---|
| 1 HIGH | SERR cleared after the wait for ready | CURED by reading; not run on metal |
| 2 | Root goes read-only during a slow reset | CURED |
| 3 | Failed flush still leaves a disk that starts | CURED, except L2 |
| 4 | Time can end between remove and write | CURED in `put_file_said`; MOVED: `swap_in` on FAT has it (L4) |
| 5 | Four masked waits on the root's lock | `kb_bind_root` CURED; three NOT CURED (M5) |
| 6 | Flush left with 3.3 s | CURED after a miss; NOT CURED at a save's end (M4) |
| 7 | NVMe late flush not counted | CURED |
| 8 | Drawing task gives up at 100 ms | NOT CURED, accepted (L7) |
| - | "flush ok" said when not asked | CURED ("not asked") |
| - | Masked system calls spin behind a save | NOT CURED |
| - | Two holes in the text of diff 2 | CURED in the text |

## xhci/mod.rs, line by line

**Clean.** The file at 63922b7f0 with diffs 1 and 3 of `docs/dev/evidence/storage/XHCI-ASK.md` applied is identical, line
for line, to the file at b6205f9b8. Nothing else changed, not a comment and not a space. Diff 2 is NOT applied: none of its
names (`BOT_LOSSES`, `BOT_UNSAVED`, `usb_barrier`, `storage_sync_cache_on`) is in the tree under `unaos/`.
- Diff 1 (H1), `:8723`, `:8755`, `:8757`, `:8922`, `:11481-11485`: a slot that went away in a transfer answers NoDevice
  instead of panicking. Right.
- Diff 3 (D6), `:8525-8526`, `:9042-9044`: a folded read reports its residue; the four read checks in `drivers/block.rs`
  (`:706`, `:1385`, `:1527`, `:1599`) refuse it. Right. A flaky reader now gives an error where it used to give old bytes.

## Diff 2 (D7, SYNCHRONIZE CACHE): the design is right; do not apply it as written

Right: "unwritten" is remembered per stick, a reset or a port power cycle meanwhile is a loss, a flush that needed a reset
is an error, ILLEGAL REQUEST alone means "does not know it". Before the owner is asked:
1. **The diff does not do what its text says.** The text says `barrier` calls the flush for `Global` too when that is a USB
   disk; the diff changes only the `Usb` arm. `Global` (`drivers/block.rs:6212-6219`) would still answer IssueOrderOnly,
   while `losses` counts for it. A UnaFS root on a stick reached as `Global` would never be flushed, its bit never cleared,
   and each later reset would fail one more save. Must be fixed.
2. **The time.** A real stick may need longer for this command than an ordinary transfer gets. A timeout here resets the
   stick, which may lose the cache the flush was for. Give this command its own longer bound. Nobody has timed a real stick.
3. A stick that does not know the command never clears its bit, so every reset costs a failed save. Clear the bit on
   ILLEGAL REQUEST, or say that the cost is accepted.
4. One loss count for all sticks: a second stick's save can fail for the first (declared).
5. The port power cycle leg has not been run (declared).
