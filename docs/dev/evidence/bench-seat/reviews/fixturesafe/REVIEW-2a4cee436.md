REVIEW: PASS WITH CONDITIONS

FIXTURESAFE round 4, `c6993b2fd..2a4cee436` (last code commit 23c3c7f02). Read by sha in UnaOS-rmbp. Nothing built, run or edited.
Paths are under `unaos/crates/kernel/src/`. No condition below holds the landing.

## Blockers from c6993b2fd

**B1: closed.**
- `battery_row` (`arch/aarch64/syscall.rs:4573`) now reads the calling task's own `user_ttbr0` through `sched::current_task_asid`. A kernel task gives 0. The TTBR0 register is no longer asked, so a stale value cannot mark a program.
- Reused address space: `slot_claimed` rewrites the mark at every claim, before dispatch. Row 0 is never claimed.
- The battery's own kernel tasks: the F2 and F3 workers touch no disk. The bus file calls run inside the calling program's syscall, or in the launcher task. I found no battery file work in another kernel task, so the fix sends none of it to the real root.
- BATTERY-SCOPE sets the stale value by hand. It tests the decision, not that the scheduler leaves such a value. The red run shows the old code fails it. That is enough for this fault.

**B2: closed for what it asked.**
- Runs 2 and 3 (Pi): a marked leftover is taken back; a person's folder is left and every file leg SKIPs. Run 1 also shows a folder with a zero-length OWNER.TAG taken back.
- Run 4: two x86 boots of one stick pass FAT-LFN. The file rungs did not run there.
- Run 5: the login lane shows nothing about the battery.
- Run 6: the x86 ladder ran in its folder with a disk. Five planted root files with the battery's names were unchanged.
- Not shown: run 6 set UNAOS_IRQSTORAGE, and no image line sets it. So the shipped x86 ladder, which uses the deferred write queue, has not run in the folder. By reading, every drain mounts through `battery::mount` in the launcher task. No real power cut, no real card, no file held open at close.

## Conditions as built

1. NoDisk without a volume: closed for the launcher and its programs. No leg. VFS2-fat (`fs/vfs.rs:2482`) and LFNMV (`shell.rs:8596`) ask `is_open()` instead, so with a late volume they still use its root. Both SKIP on a taken name, so no file is lost.
2. AUTOLOCK label: done, in CENSUS and QUEUE.
3. `open()` after close: answers false; `ready` SKIPs. No leg; plain by reading.
4. `at_root`: launcher only; live programs keep their mark. No leg; plain by reading.
5. Empty folder: see below.
6. `..` = 0: back, on `/BOOTTEST` itself.
7. Comment: done, and it says "by reading".
8. SKIP causes: done.
Name listing in `tests::call`: reports a new name and leaves it. It sees `/home` and `/` only.

## Condition 5: can it take a person's folder?

Yes, but only an empty one named `/BOOTTEST` or `/LFNTEST`, or one holding only a zero-length OWNER.TAG. Any other entry, a folder, or a file with bytes makes it refuse (`fs/fixture.rs`, `take_vacant`), and `remove_dir` checks again. No file content can be lost. Acceptable.

## Roads left on a shipped image

I looked at the delete, rename, create and write calls in the kernel, and at the raw sector writers. All were there before this branch.

R1. **`/UNALOG.BIN` on the x86 internal SD card, at every boot.** `fs/fat.rs:4235` calls `sdhc4c_write_verify` (`:4603`, write at `:4627`). It writes 512 bytes over the start of any file of that name that is 64 KiB or more and in one run. Nothing is put back, and nothing checks whose file it is. The file is meant to be staged by the host (`fs/sdhc4c.rs:120`). Not in the census. Fix: write only when the first sector is all zero or starts with `:: SDHC4C-REC:`.

R2. **USB write test, at storage bring-up.** `drivers/xhci/mod.rs`, `mission_write_selftest` (`:13398`). It changes one sector near the end of the stick and puts it back from RAM. It keeps out of GPT, MBR partitions and FAT. A stick with no signature in sector 0 (a whole-stick file system of another kind) counts as raw, so the sector can belong to a file. A cut or a failed restore loses it. Fix: use a sector only if it is blank, as `drivers/sdhc.rs` does.

R3. **`storm <n> fat`, Pi, typed.** `shell.rs`, `storm_fat_writer` (`:6841`), raw leg. When the stick's FAT does not mount, for any error, it writes the second-last sector up to 300 times and restores it from RAM. There is no partition or blank check. Fix: as R2.

R4. **`tests prefs` and `tests autolock`, typed.** Known: they replace or delete settings files and restore from RAM (QUEUE PREFSFIXTURESTORE).

R1 is the only one that loses bytes with no power cut or write error.

Looked at and not a road: the SDHC sector tests (outside partitions, blank only), `tests ahciw` (outside the volume), `tests nvme` (QEMU disk only), the Orin and Pi install ladders (knobs not on the image lines), the login fixtures (`loginst` only). INSTALLDEMO is on the two x86 image lines, where the scratch-disk format also needs `tests-at-boot`.
The boot recorder re-creates a short `/UNAOS.LOG` (`flight_recorder.rs`, `reserve_log`). That is product code, not a test.

## Conditions of this review (queue; none holds the landing)

1. R1, high: one check before the write, and a census row.
2. R2 and R3: the blank-sector check, and census rows.
3. One typed `tests ladder` on the shipped x86 knobs, with a disk.
4. VFS2-fat and LFNMV: SKIP when the battery has no volume.

## Not checked

- The runs are the builder's; I read the lines and ran nothing.
- The search for roads was by call name. I read the suspicious hits, not all of the 340 or so registered tests, and not a write made by a ring-3 program with a name of its own.
- I did not trace the restore paths of the prefs tests again.
