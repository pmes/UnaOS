# Review of exec-storage, 40223f730..63922b7f0

By reading only, by sha. Nothing was built or run. Paths are under `unaos/crates/kernel/src/` unless a full path is given.

## Verdict

**YES, it may merge before a first boot on the MacBook Pro.** No HIGH found. By reading, a doubtful save now ends as an error with the last
saved state kept, apart from finding 3 (narrow) and finding 4 (rare). Cure finding 1 soon: it can close a healthy but slow disk until restart.

Warn the person:
- Have a backup of that disk first. Nothing here has met a real drive; the tests hide completions of commands that did end.
- A save can fail where it did not before, after any disk reset. Save again.
- If the disk stops answering for about 13 to 21 s, it is closed until restart. The last saved state stands. The machine may stand still meanwhile.
- `fsync` in a Linux program still sends no flush to the disk (docs/dev/QUEUE.md FSYNCFLUSH says so).

## The earlier findings

| # | Earlier | Now |
|---|---|---|
| 1 | MEDIUM, flush repeated after a reset | **Cured** for the reset case. `drivers/diskcmd.rs:42`, `:204`; `fs/unafs.rs:358`, `:378`, `:404-418`, `:3375`. Left: findings 3 and 4 below |
| 2 | MEDIUM, long freeze | **Partly.** Each command is bounded. A whole save is not, and waiters still spin masked (finding 2) |
| 3 | MEDIUM/LOW, DMA buffer of a closed disk | **Cured.** `drivers/ahci.rs:1326-1337`, `drivers/nvme.rs:508-525`. Bus mastering stays on, but the buffers are never freed or reused |
| 4 | Busy at a FAT barrier | **Cured.** `fs/fat/replace.rs:683`, `fs/vfs.rs:5610`, `:5656` |
| 5 | Unreadable clean mark | **Cured**, best effort: when marking dirty fails, the write goes on (`fs/removable.rs:778-803`) |
| 6 | IRQ reader after a swap | **Cured** for the folder number. A swap inside one request is still open, and the ledger says so |
| 7 | Port left stopped | **Cured.** `drivers/ahci.rs:715`, then `settle` |
| 8 | Boot wait per silent port | **Cured.** 1 s for the command (`drivers/ahci.rs:190`) |
| 9 | Eject after a part-way write | **Cured.** `fs/removable.rs:804-812` |

## New findings

### 1. MEDIUM. A reset has only 3 s, and three failed resets close the disk
`drivers/diskcmd.rs:61`, `drivers/ahci.rs:573-593`, `drivers/nvme.rs:424`, `:779`, `:803`; closing at `ahci.rs:1257-1261`, `nvme.rs:378`.

At 40223f730 AHCI gave the drive 10 s to become ready after the link reset (`T_READY_MS`), and NVMe gave what the controller itself states
(CAP.TO). Now both must fit in 3 s. A call whose reset does not finish returns at once and counts a strike. Sum for a drive that stays busy:
- read: 4 + 3, then 3, then 3 = about 13 s
- write: 6 + 3 + 3 + 3 = about 15 s
- flush: 12 + 3 + 3 + 3 = about 21 s

Then the disk is closed until restart; on `/` that is the whole system. The builder's "about 25 s" is the other case, where resets work.
The text says the next caller "goes on with it" (`diskcmd.rs:16`). By reading it does not: AHCI sends a new COMRESET, and NVMe clears `CC.EN`
again, perhaps before the controller came ready. So a drive that needs 4 s never gets them.
"An SSD is back in well under a second" (`diskcmd.rs:60`) has no source. A spinning disk in the second bay is the likelier victim.
Cure: let the next caller keep waiting for the same reset; use CAP.TO; do not count a strike before the drive's own time has passed.

### 2. MEDIUM. The bound is per command, not per save, and waiters for `/` do not give their core away
- `drivers/ahci.rs:845-847`: each 512 KiB run of a read has its own bound. A save is many calls. An answer resets the strikes
  (`diskcmd.rs:175`), so a dying disk that answers each command late has no total. The wait for the loan (1.5 s) comes before the bound starts.
- `video/renderwedge.rs:198-208` and LEDGER SR10860 say that any other task gives its core away. The main taker of the mount asks inside
  `attempt_span` (`fs/unafs.rs:925`, `:6079-6088`), which is masked or preempt-off. The condition at `renderwedge.rs:206` is then never met.
  So these waiters still spin, the writers with interrupts masked.
- "The drawing task waits at most 100 ms" is per disk command. For the mount the bound is 1.5 s whenever no single command has lasted 100 ms
  (`renderwedge.rs:229`, `diskcmd.rs:142`). The test accepts 300 ms and the log has 105.

No spinlock of the disk layer is held over a wait. The mount lock is. I found no overflow: lengths are divided first and `cycles_ms` saturates.

### 3. MEDIUM, narrow. A flush the drive ANSWERS with an error is asked again and can be believed
`drivers/ahci.rs:514-517`, `drivers/nvme.rs:344-347`: no loss is counted. (Only a reset counts one, `ahci.rs:576`, `nvme.rs:439`.)

Sequence: a save larger than the hold spills blocks to the disk directly (`unaos/libs/fs/unafs/src/fs.rs:2866`). The split commit's flush
answers an error (`fs.rs:887`). The kernel then commits the whole (`fs/unafs.rs:4723-4724`). That writes the held blocks again
(`fs.rs:2441`), not the spilled ones, and flushes a second time. If the drive dropped a failed sector and now says Ok, the root names a lost
block. The same holds for two users of one disk: only the first hears of the error.
Cure: count a loss when a flush is answered with an error. One line in each driver.

### 4. LOW. A drive that restarts itself between two commands is not noticed (AHCI)
`drivers/ahci.rs:683-684` clears PxSERR and PxIS before each command without looking at them. The bit that says "the device was exchanged or
re-initialised" goes unread. If the drive is ready again before the next command, nothing misses, no loss is counted, and the flush answers Ok.
Cure: look at PxSERR.DIAG.X first and count it as a reset.

### 5. LOW. AHCI can skip the "same disk" question
`drivers/ahci.rs:544-549`. If the IDENTIFY inside `recover` times out, the port is left running with that command on it. When it ends late, the
next caller's `settle` calls the port quiet, and serial and size are never compared. It needs a disk swapped in that moment. NVMe always
resets again there.

### 6. LOW. The installer does not use the flush's answer
`drivers/block.rs:3682-3690` only logs `flush=FAIL`, and `losses` is not asked. `install/selfinstall.rs` says "the SSD now carries UnaOS" before
that flush. Older than this delta, but `block::losses` now makes the cure cheap.

### 7. LOW. Words that say more than the code does
- `drivers/block.rs` at `losses`: "a drive that missed a flush is counted here too". Not after an NVMe Abort, which is harmless.
- LEDGER SR10860, "about 25 s at worst": no run closes a disk by three strikes. The fixture closes it with a refused recovery.

## The other questions

- **Flush after reset.** Reset during the flush: Err. Reset between the last write and the flush, by a missed command: counted, next flush is Err
  once. Reset during a write that then succeeds: counted, because the write marks the disk dirty first (`ahci.rs:498`, `nvme.rs:312`). The raw
  driver flush still answers Ok; the comparison is in the callers: UnaFS, the FAT replace, `diskflush`.
- **UnaFS on Err.** The root is written only after the first flush answered Ok (`fs.rs:2419-2421`). On Err the transaction is undone from the disk.
  If the flush after the root fails, the disk is read back, with the read-ahead emptied. The caller gets an error. The split commit's device
  leaves the loss for the mount to hear, so the whole commit after it is refused too.
- **A closed disk.** Every later call gets an ordinary error before any buffer is touched. No panic or freed DMA found. There is no reopen on
  replug: closed until restart. Nothing leaks per closed disk.
- **The root disk closes.** There is a stated end by reading: "Saving is paused", then "Storage read-only ... until this computer is restarted"
  (`fs/unafs.rs:8252-8263`). A program whose page cannot be read ends. I did not trace whether the card can be drawn when its own files are on that disk.
- **`callout::post`.** Not changed in this delta. It is a notice, not a completion, so no waiter depends on it. When the lock is taken or the
  queue is full, the notice is dropped and counted (`video/notify.rs:172-182`). `fs/removable.rs:1286` ignores that, so "Disk not mounted" can be lost.
- **Concurrency.** The counters are atomics changed only by the task that has the disk out. I found no new lock order and nothing taken in an
  interrupt. The NVMe interrupt handler only sets a flag.
- **Tests.** The file leg of `tests diskslow` now allows a save to fail if it says so. That follows from the new rule: 22 of 25 say so. Not a weakening.
- **No new unsafe in the drivers that I would object to.** No allocation in an interrupt path found.

## The big files

Six raw serial logs in `docs/dev/evidence/storage/`, about 15,950 of the 17,119 lines, about 1.5 MB: `ask-diffs-ahci`, `green-second-ahci`,
`green-second-nvme`, `red-lows-ahci`, `red-second-ahci`, `red-second-nvme`. All from QEMU: its serial numbers, its MAC. By a word search I saw no
home path of the build machine and no password. The owner's first name is in each, in theme tags (`derived=peter-2026-08-09`). Nothing must go; `tests.txt`
holds the lines that count, so the raw logs could stay out of the tree.

## XHCI-ASK.md

`drivers/xhci/mod.rs` is not changed: identical at 227eb2e6a and 63922b7f0. I compared each hunk's lines and counts with the code by eye. They
fit. I did not run `git apply --check`.

**Diff 1 (pull during a transfer): correct, sentence honest.** The three `unwrap()` left in the Pi experiment are named.

**Diff 2 (flush for USB): the method is correct now; the block-layer half lacks one rule.** Only ILLEGAL REQUEST means "does not know it", and a
flush that needed a reset is an error. But `block::losses` answers 0 for USB. If a WRITE needed the driver's reset or port power cycle and then
succeeded, the later flush says "passed" with earlier writes perhaps gone: earlier finding 1, on a stick. Count `BOT_RECOVER_COUNT` in `losses`.
The sentence is honest about cost and about failed saves. It should add that writes lost in an earlier reset are not noticed, until that is cured.

**Diff 3 (short reads): correct, sentence honest.** The controller's own count is used, so a good stick with a false residue is not newly refused
by it. The block-layer refusal was in three of four reads in the run, and no short read was made; the file says both.

## Not read

The six logs, except searches. `tests.rs`. `drivers/sdhc.rs`. `rawrote`, `splitread` and `RaSet::read`. `fatswap_core`. Most of the installer. The dialog
code that draws the storage card. What other cores need from a core that is masked for 15 s. The recovery ladder of the USB driver
(`recover_bot_full`, `bot_rescue_escalate`, `rescue_port_cycle`). `sync::Mutex`. The size figures in `kernelwall.registry`. The AHCI and NVMe
specifications were not opened; what I say of them is from memory.
