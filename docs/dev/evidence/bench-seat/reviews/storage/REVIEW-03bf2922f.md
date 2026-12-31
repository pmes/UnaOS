# REVIEW exec-storage at 03bf2922f (701943c4b, 5ebc7db9c, 03bf2922f after b6205f9b8)

Every finding is READ. Nothing was built, booted or tested for this review. Where a run is named, it is the author's and
its log was read. Paths are under `unaos/crates/kernel/src/` unless they start with `unaos/` or `docs/`. "Older" means the
fault was there before these three commits.

Counts: HIGH 0, MEDIUM 5 (3 of them older), LOW 11.

## The two answers

**Merge these three into the boot tree: YES.** Claim A and claim B hold by reading. No case was found where they are worse
than b6205f9b8, and without them a start without the stick beside macOS cannot find a root at all. Cure M1 before the
laptop is used: it is a few lines.

**Install beside macOS on that laptop and start without the stick: it will probably work if Apple's picker lists our
partition, and that is not known.** Details and warnings are at the end.

## MEDIUM

**M1. One missed read at the start can leave the laptop without a root until it is restarted.**
`unaos/libs/sys/amber_core/src/gpt.rs:589-608`, `fs/fat.rs:2037-2070`, `fs/bootdisk.rs:980`, `:598`, `:614`.
- What happens: Apple's partition is read, then the read of OUR first sector answers Busy (another task has the disk; the
  drawing task is refused after a short wait) or a passing error. `choose_volume` passes over it and returns Apple's
  partition as a success. The survey sees a good volume without a kernel, so neither `unread` nor `walk_busy` is set. "No
  root" is stored in `PENDING` and is asked again only when the set of disks changes. With the internal disk alone it
  does not change.
- 5ebc7db9c did not have this: there the error came out and the survey tried again. 03bf2922f brought it in. Its message
  says the cost is "that one mount"; for the survey the cost is the whole session.
- After the root is found the same miss is small: one `/boot` lookup goes to Apple's partition and says "not found" instead
  of "busy". Nothing can be written there, a FAT volume on a SATA disk is read-only (`fs/fat.rs:742`).
- Cure: in `scan_gpt`, when a serial is sought, nothing matched, and any candidate answered `Busy`, return `Busy`. The
  survey already retries that. For `Io`, let the survey know that a candidate was passed over, so that it sets `unread`.
  Restarting, or plugging in any USB disk, is the way out for a person.

**M2. With the stick still in, a start from the internal disk takes the stick as its boot disk.** `fs/bootdisk.rs:3042-3052`. Older.
- `pick_root` takes the first disk that carries this kernel. The order is global, USB, card, SATA. The stick has the same
  kernel, so `/boot` is the stick, while `/` is the internal UnaFS volume (`:1307`, the SATA grant is asked first). The
  loader's serial is known and is not used here. `started_from` (`:3400`) does use it, so two parts of the system answer
  differently about the same start.
- On the laptop: the system runs, but on two disks. Pulling the stick then takes `/boot` away.
- Cure: in `pick_root`, among the disks with a hit, prefer the one whose `vol_id` is the loader's serial when that serial
  counts. For the owner: take the stick out before power-on.

**M3. The copy of the stick's UnaFS volume fails if the running system saves anything meanwhile.**
`install/unafsmirror.rs:102-127`, `install/selfinstall.rs:1039-1045`. Older.
- The copy is read sector by sector, takes minutes for 4 GiB, and is refused at the end (`SourceMoved`) if the stick's root
  block changed. I found nothing in this path that holds back saves. A log line or a saved setting is enough. The rerun
  then starts from the beginning and can fail the same way.
- The result is safe (the disk does not start), and since 701943c4b it can be tried again.
- The words shown ("NOT trustworthy") do not say to try again; only the log says "re-run when idle".
- Cure: hold back commits on the source during the copy, or say on screen "leave the computer alone and run it again".

**M4. A crafted partition table can stop the kernel.** `unaos/libs/sys/amber_core/src/gpt.rs:348-351`, `:574`. Older.
- `num_entries` is limited to 512, `entry_size` only to a multiple of 8. The array is limited by the disk's size alone, and
  `read_table_with` allocates it whole. A table with correct checksums on a 64 GB stick can ask for tens of GB, and a
  failed allocation stops the system. `scan_gpt` reaches this for every disk that is plugged in.
- Not a risk from Apple's table. Cure: refuse `entry_size` above 4096 (or anything but 128, 256 and 512).

**M5. The installed copy cannot be renewed.** `install/selfinstall.rs:1406`, `:1576`; `fs/fat.rs:742`. Known and named "owed" in the code.
- A finished beside install refuses a second one ("beside-present"), and the internal FAT volume is read-only. To put a
  newer UnaOS on the laptop, the two partitions must first be deleted in macOS. If macOS is gone, the only way inside
  UnaOS is `--erase-stranger`, which erases the whole disk.

## LOW

- **L1.** `install/selfinstall.rs:1337-1339`: `unfinished_on` turns a read error into "finished". `ahciroot.rs:71` can then
  hold a half-made volume as root, and the rerun is refused ("grant-slot-held") until a restart. Cure: return a `Result`;
  `ours_unafs_part_r` already has the `Err(())` for it.
- **L2.** `install/selfinstall.rs:348`, `:1652`: if the last sector is on the disk but the last flush and the put-back both
  fail, the install is complete, the person is told to run it again, and the rerun says "beside-present". Everything else
  was confirmed by the flush before. Cure: one sentence: "if it says beside-present, the install is complete".
- **L3.** `install/selfinstall.rs:1622`: "the table was put back as it was read and nothing else was written" is not exact. The
  mark and seven zero sectors were written in free space, and on a rerun after a cut table what is put back is the table
  without our two entries, not what was read. Both are harmless.
- **L4.** `install/selfinstall.rs:1633`, `:1669`: after a failed copy the person is told "not trustworthy" but not that the
  install can now simply be run again.
- **L5.** `fs/bootdisk.rs:3431`: `unaos_serial` reports the FIRST serial on the disk (Apple's), not that of the volume it
  then mounts. It is used only as a token and is the same both times, so nothing breaks. Cure: use the mounted volume's.
- **L6.** `unaos/libs/sys/amber_core/src/gpt.rs:351`, `install/gpt.rs:354`: unchecked `entries_lba + n`. A crafted value wraps
  round; the read then fails and the table is refused. Older. Cure: `checked_add`.
- **L7.** `unaos/libs/sys/amber_core/src/gpt.rs:591`: when the serial matches nothing on a disk, every partition's first
  sector is read at each mount, up to 128. On the laptop that is 4 or 5 reads.
- **L8.** Only the primary table is used for mounting. If it is damaged, the disk has no volumes for the kernel, although the
  backup is whole. Older. `read_cut_table` is used by the installer alone.
- **L9.** `drivers/block.rs:1206-1210`: the new doc line is right, but the paragraphs above it and `main.rs:268-284` still say
  that the loader's serial decides nothing about the root. It now decides which partition is looked at.
- **L10.** `docs/dev/OS/10_INSTALL/FLIGHT35-INSTALL.md` is out of date: §5 and §8 say a start without the card is owed, and
  A5, A6 and §7 do not know the rerun.
- **L11.** `install/selfinstall.rs:601`, `:613`: the two `.expect` of the last review are still there (whole-disk road only).

## Check 1: the start without the stick, step by step

1. Apple's firmware starts `EFI/BOOT/BOOTX64.EFI` from our partition. NOT KNOWN on this machine, see check 8.
2. The loader reads sector 0 of the partition it was loaded from and takes the serial (`unaos/crates/bootloader/src/main.rs:193-250`).
   `kernel.elf` comes from the same partition.
3. `main.rs:286` stores the serial on every build, before any disk is up.
4. SATA disks are asked last in the list (`fs/fat.rs:1973`). The internal disk never becomes the global slot (`drivers/block.rs:2774-2803`).
5. `mount_source(Ahci)` → GPT → `scan_gpt` → the partition with the loader's serial: ours, not Apple's.
6. The survey compares files with the running kernel and finds itself: a root exists.
7. `unafs_state` asks `ahciroot` first. The disk is a stranger's with exactly one UnaFS partition, of our type, not
   unfinished. The grant covers that partition only, and `/` is bound there. This bind does not pass the "nobody signed in"
   gate (`fs/unafs.rs:723`), so the accounts can be read.
8. All later mounts go through the same `mount_source`, so they get the same partition (except M1).

Is there still a path that takes the first FAT or the wrong disk?

| Path | Now |
|---|---|
| `mount_source` on the internal disk | ours; Apple's only by M1 or with a serial of zero |
| Survey, two disks | the stick wins `/boot` (M2) |
| `volume_serials` (the installer's guards) | all partitions, unchanged, the safe direction |
| `fat::mount()` (global slot) | never the internal disk; without a stick it answers "no disk" (older) |
| Disks with an MBR and no GPT | the first FAT, as before |

**Started from the stick after an install:** the internal disk's Apple partition is mounted as before, because the serial
does not match. I found nothing that relied on "first FAT" and is now broken. But `/` is then the INTERNAL UnaFS volume, not
the stick's (by design, FLIGHT35-INSTALL.md §5).

## Check 2: the serial

- FAT32 at offset 67 and FAT16 at 39 are both handled, and the loader and the kernel use the same test for FAT32. exFAT gives zero.
- Our partition gets a random serial at each format, never one of the values that do not count (`install/fat32.rs:68-88`). It
  carries the 0x29 byte that the loader asks for.
- Zero, the `fatfs` default and two old constants do not count. Then the first FAT is taken: beside macOS that means no root.
  There is no second road. On this kind of Mac the loader did read a real serial from the card (`0xfe340755`, flight 35).
- The same serial twice on one disk: the first in the table wins, and one line says so. For Apple's and ours by chance: about 1 in 4 billion.
- Loader started from another copy (for example one copied to Apple's partition): the kernel takes that partition. Right.

## Check 3: tables

- At most 512 entries are decoded and 128 asked. `first > last`, or outside the usable range: the whole table is refused.
  Overlapping entries are not refused for mounting; each volume stays inside its own entry. Size of the array: M4. Overflow: L6.
- Hybrid MBR (Boot Camp): the GPT is asked first and is valid, so it is used. The installer never writes sector 0, so the
  hybrid entries stay as they were.
- 4K-sector disks: `mount_source` answers "unsupported". The SATA driver registers 512 bytes always.
- Backup table: L8.

## Check 4: the mark

What it is: the first sector of our start partition holds a fixed text, the disk's GUID, both partitions' GUIDs and
extents, and a SHA-256 of those (`install/selfinstall.rs:1286-1299`). It has no boot signature.

Order: mark → flush → backup table → flush → primary table → flush → files → flush → the real first sector → flush.

| Question | Answer |
|---|---|
| Taken by accident? | No path found. Type, name, GUID, attributes, disk GUID, both extents and the hash must all agree. |
| By malice? | Only by someone who can already write that disk. The hash is no secret. What could be lost is a partition with our names. |
| A finished install taken for half-made? | No: the last write replaces the mark. |
| Half-made taken for finished? | Only on a read error (L1). It cannot start: there is no boot sector. |
| Died after the table, before the mark? | Not possible unless the disk lies about its flush: the mark is confirmed first. If it did: "beside-present", and the person deletes UNAOS-ESP and UNAOS-UNAFS in macOS. |
| Half-made by an installer older than 701943c4b? | No mark, so the same refusal and the same cure. |
| Same extents as it would plan now? | It reuses the extents in the table and does not plan again. The mark ties them to the first try. If the stick's volume has grown past the partition, it refuses. |
| Table cut in the middle? | Recognised only with the mark; else "gpt-not-standard", nothing written. `probe` calls such a disk a stranger, so the whole-disk road is not offered as a plain install. |

Writes stay inside the grants. `mint_beside_part_grant` (`install/partition.rs:1641`) covers start of ours to end of ours and
is refused if any OTHER entry overlaps, so a partition placed between our two stops the rerun. `mint_beside_table_grants`
(`:1664`) covers the two tables and not sector 0. On a rerun the check runs against the table without our two entries,
which is right because those were matched by the mark first.

Old data in the free space does no harm: the FAT area is zeroed before the format (`install/partition.rs:885-889`).

## Check 5: `ahciroot`

Unfinished means that the mark is there. The count comes first: two partitions with UnaFS content on the disk give no root at
all, finished or not. So a second one is never picked by guess. The rerun reuses the same two entries and makes no second one.

## Check 6: what the tests show

The run is real: `m1a.log` and `rawlogs/r5-m1-ahci.log` carry `stopped=45 ... rerun=45/45 same_place=45/45 alike_taken=0/5 finished_taken=0 -> PASS`.

`tests/volume.rs` (5 tests) tests the choice rule well, on lists of numbers. It does not test `scan_gpt`, the reading of a
boot sector, or what the survey does with the answer (M1).

The 45-stop trial (`beside_rerun_leg`) is weaker than its words:
- "Starts" means that the first sector ends in 55 AA. No firmware, no loader, no file read back at that point.
- It repeats the installer's steps in its own copy. `write_beside` itself, `probe`, the grants, the token and the UnaFS copy are not run.
- The disk in memory keeps every write in order. A real power cut loses cached writes out of order; that is not modelled.
- The stranger is one partition of a made-up type. There is no Apple start partition.

Missing cases: Busy on our partition (M1); the stick in while started from the internal disk (M2); a partition between our
two; two pairs that look like ours; a read error while the mark is read; the source volume grown between two tries;
`ahciroot` on a half-made disk; a real start.

The boot tree has the two right lanes: 185ba3001 (Apple's partition first) and 2c81e147f (cut off, then run again). Both
commits say that they were not run. Neither contains 03bf2922f.

## Check 7: house rules

- No new panic, unwrap or unchecked index that disk contents can reach was found in the three commits. `without` indexes by a slot
  that `decode_array` has checked. All new loops are bounded.
- Commit messages: they name what was not run. "the wall check as a whole" and "a real rerun on a SATA disk" were not run.
  03bf2922f understates its cost (M1).

## Check 8: Apple's picker

Established from the code and the notes:
- We write a 512 MiB FAT32 partition of the EFI type, with `EFI/BOOT/BOOTX64.EFI` and `kernel.elf`. The installer refuses a source without both.
- We write no firmware variable, no label file and no icon.
- On this kind of Mac (MacBookPro10,1) the picker did list the CARD as "EFI Boot" and start it, many times.
- Without Option the Mac starts macOS (rmbp-ledger A4).

**Cannot be known without the machine:** whether the picker lists a SECOND EFI partition on the INTERNAL disk.
FLIGHT35-INSTALL.md §5 and AUDIT row 11 both call this unmeasured, and no later record of it was found. Also unknown: which
name and icon it gets, whether it can be told from the stick, and whether macOS `bless` accepts it.

## Install on that laptop: what is likely, and the warnings

Likely: the plan is printed, the install takes many minutes, and the first try may fail because the stick saved something
(M3). A second try is now accepted. If the picker lists the partition, UnaOS should start without the stick with its root on
the internal disk. No path was found that writes into a macOS partition; the disk's partition tables are rewritten.

1. **Before anything:** run both boot-tree lanes on a tree with 03bf2922f. If the beside start or the rerun is red, do not install.
2. The space must be UNALLOCATED. An empty partition made for UnaOS is not free space, and the install is refused. At least
   about 4.6 GiB in one piece, more if the stick's UnaFS volume is larger than 4 GiB.
3. First `install ssd --dry-run`. The free range must be the one he made. Photograph it, and copy the token from it.
4. During the install leave the computer alone, on mains power.
5. If it fails, run the same command again. "beside-present" means a finished install, or an old one without the mark.
6. Shut down and TAKE THE STICK OUT before the first start (M2). Then hold Option.
7. If no second "EFI Boot" is shown, that is the unknown of check 8, not a failed install. The stick still starts.
8. If UnaOS starts but says it has no root, restart once (M1).
9. After the install a start from the stick also uses the internal UnaFS volume as `/`. Changes made there are changes to the installed system.
10. Without Option the laptop starts macOS.
11. Keep the stick. The installed copy cannot be updated or reinstalled without deleting its two partitions (M5).
