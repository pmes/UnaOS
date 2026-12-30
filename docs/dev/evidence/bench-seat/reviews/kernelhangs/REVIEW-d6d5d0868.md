# Review of exec-kernelhangs, d6d5d0868 (base bcf028b5c)

**Verdict: FAIL.** Two findings are new regressions (F1, F2), and one breaks a promise the ledger makes about saved data (F3).

This was a reading by sha only: nothing was built, run or booted. "I saw no X" means only that I found none in what I read; the last section lists what I did not read.
Kernel paths are under `unaos/crates/kernel/src/`. `unafs/fs.rs` is `unaos/libs/fs/unafs/src/fs.rs`; `fs/unafs.rs` is the kernel side.

## Findings, worst first

### F1. An operation that already landed can be run a second time (new regression)
- `unafs/fs.rs:1417` writes the root record, the atomic point. `:1421` then runs `self.device.flush()?`. `stats.commits += 1` comes only afterwards, at `:1431`.
- 30919ad42 changed `drivers/ahci.rs:1032-1038` (`flush_at`) from a blocking `PORTS.lock()` to `dongle::with_port`. That answers `Busy` at once for the render task (`:1136-1155`), and after `T_CMD_MS + T_PORT_MS` for any other task.
- `fs/unafs.rs:373` now latches that refusal with `note_sector_busy`.
- If the second flush is refused:
  - The new root is on the disk, the commit answers an error, and the unwind reloads the **new** root.
  - `commits` has not moved, so `fs/unafs.rs:829` and `:845-865` see `busy && !durable` and restart the closure on a state that already holds its effect.
- On the split path, the restarted flip closure gets `Lost`, because `txn_unwind` moved `unwinds` (`unafs/fs.rs:1480-1482`). `run` then runs the whole operation again (`fs/unafs.rs:4309`). The comment at `:4297`, "nothing landed", is untrue here.
- Effect: a create or mkdir that worked reports "exists"; an unlink or rename that worked reports "no such path"; a write may leave an extra version.
- Reach: a writer on the render task needs only one other core on the port lock at that moment. Other tasks need a port hold longer than the bound, for example another flush (up to 10 s). I did not trace which saves run on the render task.
- The builder states this exact rule for the sector write (`drivers/block.rs:6017-6034`, `ahci_started`: a landed root record must never be reported as one that did not land). The flush after it was missed.
- At base, a flush failure was `Io` and was not latched, so this restart did not happen.
- **Smallest fix:** count the root write as durable as soon as `write_slot` returns Ok, and use that count as the fence. At the least, the flush after the root write must never answer or latch `Busy`: ask again within a bound, then `Io`. Add a fixture that refuses that second flush.

### F2. The volume key's masked lock is held across a whole mount
- `fs/unafs.rs:3403-3404`: `if let Some(k) = KB_KEY.lock().as_ref() { return UnaFS::mount_with_key(adapter, k); }`. `KB_KEY` is now a `MaskedMutex` (`:3398`), so its guard, and the interrupt mask, live until the mount returns.
- A mount reads the maps from the disk and can write and commit (`reclaim_drain`, `unafs/fs.rs:800-801`). `drivers/masklock.rs` itself says the lock is never held across a disk command.
- Effect: on a root with a key, every rebind holds a core with interrupts off for the whole mount, although the prebind was arranged to run unmasked (`fs/unafs.rs:664`). On a slow disk this is the class of hang the branch is meant to remove.
- **Smallest fix:** copy the key out in one statement, drop the guard, then mount.

### F3. Changed pages of a shared mapping are dropped silently when the write-back is refused
- `arch/x86_64/linuxabi/vm.rs:809`, `unmap_range` (munmap, MAP_FIXED): the result is ignored, the pages go, and munmap answers 0.
- `vm.rs:865`, `madvise` DONTNEED/FREE: the same.
- `vm.rs:617-621`, `writeback_all` (exit, execve, free): the same. With a kill pending, `busy_park` answers Stop at once, so a disk that is only busy loses the pages without a wait.
- Only `msync` (`vm.rs:887-889`) keeps the dirty bit and answers -EIO. Elsewhere there is one serial line. The LEDGER sentence in SR10336, "its pages stay dirty when the save fails", holds for msync only.
- **Smallest fix:** munmap and madvise answer an error and keep the pages. The exit path keeps asking within a bound that a kill does not cut to zero, and tells the person if it still fails. Correct the ledger.

### F4. Logout can miss a Linux program that is waiting for the disk
- `linuxabi/mod.rs:1243-1250`: `end_for` learns the owner with `i.lp.try_lock()`. On `None` it counts the program as left and goes on without `kill.request()`. Its bound is 2 s (`:1268`).
- Syscalls now hold `lp` through disk waits of up to 30 s per ask (`mod.rs:590-592`).
- Effect: such a program can outlive its person's session without being asked to end. The printed "still asked to end" is then untrue.
- **Smallest fix:** keep the owner outside `lp` in the process record, so the kill can always be requested.

### F5. A busy NVMe disk is still reported as a dead disk
- `drivers/nvme.rs:284-290`: "busy refused" answers `Err(())`, like every real failure. `drivers/block.rs:4078` and `:4080` map it to `Io`, and the NVMe flush does not latch busy (`fs/unafs.rs:373`).
- Effect: on an NVMe root, contention still fails a save, can still close the volume, and still ends a Linux program with SIGBUS. Both the LNXZEROPAGE and UNWINDPOISON fixes miss this disk type.
- **Smallest fix:** give NVMe the two-word error that SATA got, with F1's rule for the flush after the root write.

### F6. The wait is bounded per ask, not per call
- `linuxabi/sys.rs:432-434`: a 1 MiB write is 256 chunks, each of which may wait up to 30 s, with `lp` and the open file's lock (`d.k`) held. `sys3.rs:236-238` has the same shape. So do write-back per page (`vm.rs:582-592`), MAP_POPULATE (`vm.rs:800`) and the fork prefault (`cow.rs:88`).
- A sibling thread's fault gets `Answer(true)` (`vm.rs:670`) and faults again in a loop for the whole wait. That burns a core, though I do not read it as a deadlock. Processes sharing the descriptor after a fork are blocked for the same time.
- **Smallest fix:** one deadline per system call, passed down.

### F7. A task reaped just before it sleeps takes its locks with it
- The builder handled this at session end only (`mod.rs:937`). In `proc.rs:139`, `gc` tries `lp` for ever: descriptors are not cleared (a pipe's other end never sees the end), and the frames and slots stay held until logout. A `d.k` shared with another process stays locked for good.
- The window is narrow: a kill during the sleep wakes normally, and the next `again()` answers Stop.
- **Smallest fix:** refuse the reap while the task is inside a park scope, or release by owner in `gc`.

### F8. While the volume is closed, reads show the save that failed, and it later disappears
- `unafs/fs.rs:3454-3457` says the failed transaction's blocks stay readable. When the reload fails, `imap` still points at the uncommitted inodes (`:3462-3475`), so a file can read as saved and then go back at the reopen.
- The WRITEHEAL fixture checks only the length (`d.len() == 5`), not the bytes, so it cannot see this.
- **Smallest fix:** keep the last committed inode map for reads, or refuse reads of inodes the failed transaction touched. Compare bytes in the fixture.

### F9. "Reads go on" is not true when the volume is closed and the disk is busy
- `fs/unafs.rs:826`: `writeheal::head` answers false on Busy, so a pure read restarts up to its budget and ends as `MountError::Busy`. The render task is refused at once.
- **Smallest fix:** on Busy, clear the latch and let the closure run.

### F10. A truly failing disk is asked without limit
- `head` asks at most once a second, but for ever. Each ask is a full `load_committed` inside the MOUNT hold.
- `txn_guard` calls `reopen_writes` with no rate limit at all (`unafs/fs.rs:1575`). If reads work and writes fail, every write attempt reloads, reopens and fails again.
- **Smallest fix:** one shared backoff for both callers, and a state after N failures that only a remount or a person's action leaves.

### F11. The two sentences shown to the person can be untrue
- **"Storage read-only"** is never withdrawn or followed up. `head` resets its flag silently on success, so "nothing can be saved to it for now" can be stale a second later. It does not name the disk.
- **"part of it could not be read from the disk"** is shown when no read failed:
  - the file shrank between stat and read (`vm.rs:438-459`)
  - the object is gone (`vm.rs:352-354`)
  - the disk was only busy
  - the 64-slot park table was full, so there was no wait at all (`drivers/block.rs:5772`, `vm.rs:643-650`)
- **Smallest fix:** post "saving works again" on reopen, and choose the sentence by cause.

### F12. A store made during a write-back can be lost (older race, now much wider)
- `vm.rs:582-606` copies the page, may wait up to 30 s, then clears DIRTY without looking again. The TLB flush comes once, at the end of msync (`:888`). A store by another thread in between is marked clean.
- **Smallest fix:** clear DIRTY and flush first, then copy and write; set it again on failure.

### F13. Roads that still turn a refused read into "absent", or hide the disk's error
| Place | What the caller sees |
|---|---|
| `fs/vfs.rs:1930-1931`, `:1945-1946`, `:1960`, `:1964` | any error in `resolve_path`/`read_inode` = "no such path" (busy is latched and restarted; a real disk error is not) |
| `fs/vfs.rs:1900-1906` | an unreadable inode lists with size 0 |
| `linuxabi/ldso.rs:102`, `:104` | `.ok()?`: an unreadable library = library absent |
| `linuxabi/ldso.rs:185` | an unreadable dynamic program = static, then ENOEXEC |
| `linuxabi/ldso.rs:85` | `let _ = populate_wait` |
| `linuxabi/vm.rs:475` | -EFAULT instead of -EIO or -EAGAIN |
| `linuxabi/sys.rs:171` | any error on a mount's ancestor = an empty folder |
| `linuxabi/sys.rs:254` | any open error of a folder = a pin by path |
| `linuxabi/sys.rs:395` | -EFAULT after the file position moved or pipe bytes were consumed: data lost |
| `fs/trash.rs` `stat` | any error = absent (filed by the builder as TRASHSTATBUSY) |
| `fs/openobj.rs:379` | a busy stick at open = "io"; `fat_io` was not used here |
| `fs/openobj.rs:416`, `:572-574` | a busy stick = "medium changed", answered as "io", before the converted lines are reached |

- The last row defeats part of the fix. `fat_now` calls `same_medium` first, and `is_ok_and` turns Busy into false, so the two `map_err(fat_io)` below it (`:424-425`) are not reached. **Smallest fix:** make `same_medium` return a `Result` through `fat_io`.
- `fat_reap` (`fs/openobj.rs:594`, `:596`) also drops an orphan's record on a busy disk. The clusters are lost until a repair; no file is damaged.
- `sys_spawn_path` (`arch/x86_64/syscall.rs:30781`) already owns a park scope, so the nested one cannot renew it: the native loader's bound is about 6 s, not 30 s. On aarch64 `diskwait` is one ask, with no wait.

### F14. A flush keeps its core for up to 10 s with preemption off
- `drivers/ahci.rs:1038` runs the flush inside `with_port`. Other waiters' bound is shorter, so a slow flush now answers Busy to them, which also feeds F1. `ahci_started` can add up to 1.5 s inside a masked MOUNT write hold.
- **Smallest fix:** state this in the ledger as a known hold, and make waiters' bound cover a flush.

## Answers to the questions

### LNXZEROPAGE
- **(a) Re-check and double map:** reads well. `fault` releases `lp`. `ask` finds the region again and re-checks protection, and `populate` (`vm.rs:427`) returns a page already resident. `populate_wait` keeps `lp`, so nothing changes under it. `gc` waits for all threads to be gone. I saw no double map and no map into a freed region.
- **(b) Short reads:** tail pages are right (`vm.rs:442`; the rest stays zero). A file that shrank is refused, not zeroed, but with the wrong sentence (F11).
- **(c) Killable, bounded, never masked:** killable, yes. Bounded per ask only (F6). `busy_park` refuses when preemption is off or `NoPark` is held, and #PF has no IST stack (`gdt.rs`), so it sleeps on the task's own stack. It does sleep holding `lp` and `d.k` (F4, F6, F7).
- **(d) Unconverted roads:** F5 and F13.
- **(e) Refused write-back:** kept by msync, silently dropped everywhere else (F3).

### AHCIREGLOCK
- **(a) Inside masked holds:** mostly copies and swaps, with prints after the drop. Exceptions: F2; `bootdisk.rs:588`, `:593`, `:602`, `:605`, `:3111`, `:3120` clone, allocate or drop a `Survey`; `bootdisk.rs:2884-2886` and `fs/unafs.rs:3053` push to a Vec; `bootdisk.rs:2899` builds a String.
- **(b) Lock order:** I saw no new inversion among the converted registries. F2 is the one place where a registry lock encloses the disk locks.
- **(c) Nesting:** `MaskedGuard` drops the lock, then the mask, and `IrqMask` restores the state it found. Two guards dropped out of order would unmask inside the second. The type does not prevent this; I saw no instance.
- **(d) aarch64:** `IrqMask` saves DAIF and masks IRQ only (`arch/aarch64/mod.rs:392-418`), so FIQ is not covered. I saw no take of these registries from an interrupt handler, but I did not list every handler.
- **(e) Not converted (plain `Mutex` by declaration):**
  - `smart.rs:293` DISKS; `removable.rs:87`, `:89`, `:383`, `:634`, `:638`, `:639`, `:694`; `exfat.rs:72` CACHE; `volbind.rs:59` INST; `volumes.rs:127` WITHDRAWN; `vfs.rs:4040` HOTPLUG; `install/selfguard.rs:111` CACHE; `ptpfs.rs:80`
  - `openobj.rs:81` OPEN and `:152` REAP (the takes I read are masked by hand)
  - `block.rs:3625` AHCI_LIVE_GRANT and `:3923` NVME_ROOT_GRANT (the takes at `:3731` and `:4029` are masked by hand)
  - `nvme.rs:196` CTRL, `ahci.rs:244` PORTS (preemption off at each take); `sdhc.rs:971` and `emmc2.rs:170` CARD
  - `fs/unafs.rs:3478-3484` KB_*, `:4708` BIND_OUT, `:5792` WROTE, `:5946` WARM
  - `pairs.txt` calls several of these masked or try-only, and says no tool enumerated them. The registry's own line for `masklock.rs`, "the lock every disk registry is held by", is therefore too wide.
- **(f) The MASKLOCK fixture:** it measures the precondition only: a holder of BLOCK_DEVICE is not switched out while masked (red without the mask, switched_out=25). It does not build the reported hang, MOUNT held with preemption off against AHCI_DISKS.

### UNWINDPOISON
- **(a) What is reread:** root, active slot, inode map and its tree, refcount map, migrate state; held blocks are cleared (`unafs/fs.rs:3484-3499`). This is the same set as the ordinary unwind. Not reread: `superblock`, `key_slot`, `rocompat` (by design); `root_flags` is only OR-ed.
- **(b) Open handles:** a pin carries the inode id and the size is read per call, so handles follow the reloaded state. A staged commit from before answers `Lost`, because `unwinds` moved. `set_key_slot` and `replace_key_slot` (`:1214`, `:1238`) have no closed gate.
- **(c) Real failures:** no backoff and no end (F10).
- **(d) Notice and lost saves:** the notice is not withdrawn (F11). The failed save's own caller gets the error, but the person can read back data that later vanishes (F8), and a landed save can be reported as failed (F1).
- **(e) Concurrency:** the retry runs inside the MOUNT hold, so it is serialised with writers. I saw no race there.

### Also asked
- **Diff after the second green lane:** it is not in git; each commit holds only the final form. By `lanes.txt` it is the fixture's clock, witness-only gating and imports. In the final `masklock.rs` the fixture is compiled only for x86_64 with `witness`, so by reading it cannot change production behaviour. Still, the exact tip has no green lane.
- **`sync.rs` re-export:** a small weakening. `sync.rs:17` re-exports `Deref`/`DerefMut`, and two `mitem` rows (`scripts/kernelwall.registry:671-672`) whitelist a false positive. Fixing how the scanner reads `core::` paths is cleaner.
- **The two sentences:** both are untrue in reachable cases (F11).
- **Guarded files:** the 28-file list contains none of them.

## Evidence gaps
- All three lanes ended rc=1 with long FAIL lists. They include LINUXABI-KAT2/3/4 and SELFBUILD1-4, which exercise the converted calls. The second green lane adds PREEMPTAUDIT, PREFSBUSY, FATREPLACE and others over the first. There is no base-lane list, so I cannot tell old failures from new ones.
- WRITEHEAL ran green in one lane only.
- By the builder's own words, not run: a kill during the wait, a FAT root, metal, the notice on the glass. No fixture refuses the flush after the root write (F1).

## Not read
- `unafs/fs.rs` `grow` (`:4631-4690`), for a stale superblock.
- The heap lock's own masking, which matters for allocations inside masked holds.
- Every take of the unconverted registries, and every interrupt handler.
- Which task runs the `linux` verb's `run_inner`: it can now sleep, while `block.rs:5533` says kernel tasks never open a scope.
- The context in which `writeheal::tell` posts its notice.
- The error mapping inside `fat_pin_write`.
