# REVIEW 03bf2922f..b3a392072 (exec-storage)

Independent, hostile, by reading only. Nothing was built, booted or tested.
Paths are under `unaos/crates/kernel/src/` at b3a392072 unless written otherwise.

## Verdict

**Merge into the first-boot tree: YES, WITH CURES.** HIGH 0, MEDIUM 5, LOW 11.

- I found no path that writes outside the planned free extent plus the two table areas, and no foreseeable refusal (name, size, missing root key) that comes after the first write.
- Cure M1 before the flight. It is a kernel panic, and the cure is one line.
- M2 and M3 are best cured too. If they are not, the person has to be told about them.
- `drivers/xhci/mod.rs` is **UNCHANGED**: the diff of the whole `drivers/xhci/` directory over the range is empty.

## HIGH

None found.

## MEDIUM

**M1. A write that lands as the copy ends can panic the kernel.** `fs/copywatch.rs:27-34` and `:97-103`
- What happens: `mark` tests `ON` without the lock (:27), then takes the lock (:30), then indexes `m.bits[..]` (:34). `Watch::drop` clears `ON` and empties `bits`, but leaves `first` and `sectors` as they were. A writer that passed :27 before the drop and gets the lock after it computes a valid stretch and indexes an empty Vec.
- How a person meets it: any program or service saves to the stick's UnaFS at the moment the UnaFS copy finishes. The window is narrow. The machine panics after the table is written and before the ESP's first sector is. The unfinished mark is still there, so by reading the rerun recognises the disk. The Mac's partitions are not touched.
- Cure: test `ON` again under the lock, or set `sectors = 0` under the lock in `drop`. Use `get_mut` in place of the index in any case.

**M2. Started from the stick, `/boot` can still be the internal disk.** `fs/bootdisk.rs:591-612`, `:2886-2918`, `:3057-3068`, `:3259-3265`
- What happens: `root_pass_service` surveys on the first pass that has ANY block source. SATA is there from the PCI scan; a USB stick publishes later (the file's own text, :574-579). If the internal disk already holds a finished install with the same kernel, `pick_root` finds no disk with the loader's serial and falls back to the first hit (:3067). That answer is cached for the whole boot (:610). `unread_hold` does not help: it acts only when a disk that IS present did not answer (`v.unread`).
- How a person meets it: install, then start from the stick again (to repair, or because the internal start failed). `/boot`, and whatever is written there, is then the internal ESP and not the stick. It does not affect the very first install, because the internal disk carries no UnaOS kernel yet.
- Cure: when `loaders_serial()` is `Some` and no present disk has it, hold the root for a bounded time (a few seconds, or until USB enumeration has settled). Then fall back, with a line that says so.

**M3. One write that needs a disk reset dooms the install, and the person is told only at the end.** `drivers/diskcmd.rs:371-383`, `drivers/block.rs:3679-3682`, `install/selfinstall.rs:1740`, `:1776`
- What happens: INSTALLWAIT gives a write 6 s and then a reset and a resend. The reset counts a loss when writes are unflushed, and `GrantHold::saved()` compares the loss count with the one at the start of the hold. After one such reset every later `saved()` in that hold is false. The commit text "one slow write does not end an install" is therefore true only for a write that finishes without a reset.
- How a person meets it: a worn SSD stalls once. The whole copy runs on, then ends with NOT_SAVED. It is safe: the head is not written, the mark stays, and the same command can be run again.
- Cure: ask for losses after each stage and stop there with a sentence. Better: flush after each stage and take a new baseline, so that only the stage that lost writes is repeated.

**M4. The new boot tests cannot see the cures being taken out.**
- COPYWATCH: the leg calls `writing()` itself. Removing the hooks at `fs/unafs.rs:307` and `:343` leaves it green. There is no concurrent writer, and `clone_span` is not driven.
- INSTALLWAIT: the leg (`drivers/diskslow.rs`, about :247-252) calls `patient()` itself. Removing the calls at `selfinstall.rs:473` and `:1674` leaves it green.
- LONGNAMES: nothing tests that `foreseen` runs before `BootLast::begin` on the real roads. No leg runs `write_beside` itself.
- SATASIG: no test at all, and the author says it was not run.
- BOOTNAMED: only the pick rule is tested, not the late stick (M2).
- Cure: drive the real entry points. Write through `SdSectorDevice` while `clone_span` runs, and run `write_beside` on a slow RAM disk with an unwritable name, asserting that no sector was written.

**M5. A finished install beside macOS still cannot be renewed.** `selfinstall.rs:1528`, `:1699`; previous review M5
- What happens: a second run answers "beside-present". b3a392072 is a proposal document, not a cure.
- How a person meets it: the first image has a fault, and the corrected image cannot be installed over it. The way out is to delete two partitions by hand on the Mac's disk, which is the most dangerous step a person could be sent to.
- Cure: build the renewal, or write down the exact partition removal from macOS before the flight.

## LOW

- **L1. One missed source read ends the install after the table is written.** `install/unafsmirror.rs:111`, `:120-128`. A single Busy or failed read, or a refused `Watch::over`, gives up with no retry. Cure: a few retries; take the watch before the first write.
- **L2. The person never names the place.** `selfinstall.rs:1495-1521`, `:1375`. The largest free extent is taken, and the token binds only port and sector count. If the free space changes between the dry run and the write, the same token is accepted for another range. Cure: put the first LBA and the length into the token.
- **L3. Out of memory is reported as a bad table.** `install/gpt.rs:214-217` turns `NoMemory` into `VerifyFailed`. In `probe` (`selfinstall.rs:120-130`) a Mac's disk then reads as a stranger with no readable GPT. That is safe but misleading, and it contradicts the commit text. Cure: pass `NoMemory` through.
- **L4. The random numbers are not checked.** `rand.rs:139-178`, `install/gpt.rs` about :60-72. RDRAND has 10 retries and then falls back to hashed timing jitter of unstated entropy. Nothing refuses a stuck RDRAND, two equal GUIDs, a GUID already in the table, or a new FAT serial equal to a "does not count" constant. With a working RDRAND the chance is negligible. Cure: compare and draw again.
- **L5. Equal FAT serials on two disks.** `fs/bootdisk.rs:3067`. The first in list order wins, so the stick beats the internal disk whichever one was started. Reached only by bitwise copies or old installs; new installs are salted. Cure: say it on the wire, as is done for two on one disk.
- **L6. SATASIG small faults.** `drivers/ahci.rs:952-967`, `:1000-1012`. A failing `port_stop` returns with no line and no count. Missing DMA memory is reported as "no-signature". There is no wait for ready after the link reset, so a slow disk can be declined. Cure: name each reason, and add a bounded ready wait.
- **L7. The FAT judge shares helpers with the writer.** `unaos/libs/sys/amber_core/src/fat32_check.rs:17` (`short_sum`, `UNIT_AT`, `name_ok`, `short_char`, `folded`). An error in one of them passes in the kernel. The kernel's own reader has its own checksum and offsets (`fs/fat.rs:360-430`). Cure: have the leg read a long name back through `fs/fat.rs`.
- **L8. A read error counts as "finished".** `selfinstall.rs:1452-1454`; previous L1, uncured. Cure: return the error.
- **L9. `.expect` on the whole-disk road.** `selfinstall.rs:636`, `:648`; previous L11, uncured.
- **L10. The first 8 sectors of the ESP are judged from memory.** `selfinstall.rs:430-438`. They are written last and never read back off the disk; the flush is the only check. Cure: after `finish`, read the 8 sectors and compare.
- **L11. Everything on the stick is copied.** `install/clone.rs:71`, `:117`. Files a Mac left there (`.Trashes`, `._*`, `.Spotlight-V100`) go along, and more than 8 folders deep refuses the install. The refusal comes before any write. Cure: leave the known Mac folders out.

## The ten questions

1. **Writes outside the free region; refusals first.** Not found by reading.
   - `gpt::add_entries` (`install/gpt.rs:405-455`) fills only all-zero slots, inside the usable range and without overlap. It writes the backup first, re-reads, and puts the table back on failure.
   - The table grants leave LBA 0 and all partitions out (`install/partition.rs:1628-1646`). `PartitionTarget::map` bounds every ESP write to the partition (`:747-754`).
   - `foreseen` runs before `BootLast::begin` on the blank road (`selfinstall.rs:625`, `:637`) and on the beside road (`:1724`, `:1741`). The rerun takes the same beside road. The Pi road also checks before `write_gpt`.
   - What can still fail after the first write is the medium, a source read (L1), a disk reset (M3) and the panic (M1).
2. **LONGNAMES.** No error found in the checksum, order, 0x40, the 13 units, terminator and fill, `~N` uniqueness, folder size across clusters, the 255 limit or illegal characters.
   - Lower-case 8.3 names get a long entry and no case flags, which is allowed.
   - By the specification Apple firmware and macOS should read the volume, and `/EFI/BOOT/BOOTX64.EFI` is plain 8.3. On the machine this is unknown.
   - "Taken as it is" holds: `fat32_tree.rs`, `fat32_check.rs`, `salt.rs`, `fat32_format.rs`, `kat_write.rs` and `tests/fat32_tree.rs` are byte-identical to 1ca51d1ac. `lib.rs` differs by 2 lines added and 2 removed.
3. **GPTBOUND.** Yes on the installer's road: entry size only 128/256/512, 1 to 512 entries, checked additions, fallible allocation of at most 256 KiB. The unafs adapter has no upper bound on entry size, but uses checked arithmetic and fixed buffers. exfat_core's own GPT reader was not read.
4. **GPTUNIQUE.** RDRAND, else hashed timing jitter; the source is named in the test line. The disk GUID beside macOS is kept (`selfinstall.rs:1519`). There is no check for duplicates (L4).
5. **SATASIG / INSTALLWAIT.** All waits are bounded, and I found no unbounded spin with interrupts off. The same command is resent in the same slot with nothing later sent between, so there is no out-of-order rewrite. After a timeout the mark stays and by reading the rerun recognises it (M3).
6. **COPYWATCH.** Every write is marked before and after, and stretches are copied again until none was marked. The copy is then the volume at one instant, with at most the write in flight torn, which is the same as a power cut. 100 rounds bound it. The fault is M1.
7. **BOOTNAMED.** Right when both disks are present at the first walk; not when the stick is late (M2).
   - Equal serials: L5.
   - `/` is a separate matter: a finished internal UnaFS becomes `/` whatever was started (`install/ahciroot.rs:86-117`). So a start from the stick has `/boot` on the stick and `/` on the internal disk. This is older than the range and by design, but a person should be told.
8. **xhci/mod.rs:** UNCHANGED.
9. **Tests.** By reading, these go red without their cure: `hostile.rs`, `volume.rs`, the GPTUNIQUE leg, the BOOTNAMED leg (pick rule only) and the LONGNAMES leg (refusals and file count). The others are in M4.
10. **For the person.** Dry run first, and compare the printed range with the free space macOS shows. Use mains power. Close other programs during the install (M1). After a failure run the same command again. Take the stick out before the first internal start, and keep it.

## Previous review (03bf2922f), state by reading

M1 cured. M2 cured only when both disks are present at the walk (now M2 here). M3 cured, with the new race M1. M4 cured. M5 open. L1, L2 and L11 are still there (L8, L2 and L9 here).

## Only read, not run

- Everything in this report. All results in commit messages are the author's.
- The author names these as not run: SATASIG in a guest; COPYWATCH and INSTALLWAIT in a guest; the BESIDEROOT boot; the GPTBOUND boot and the unafs adapter tests; the Pi's file.
- `amber_core/tests/fat32_tree.rs`: only its opening was read. The fsck.fat and mtools results are the author's claim.
- M1 and M2 come from reading the order of the code. Neither was reproduced.

## Open points

- BESIDERERUN FAILED at 141e59a27. aebd75f8e changed the leg's stops, and no later run is reported in the messages. Ask for a PASS line at b3a392072 before the flight.
- How Apple's start picker treats a second ESP on the internal disk.
- SATASIG on the real controller: how long the signature takes, and whether the disk is ready after the link reset.
- How early the USB stick publishes on the real machine, which decides how often M2 is met.
- Not read: `libs/fs/exfat_core/src/lib.rs:266` and `recover.rs`, which also read a GPT.
