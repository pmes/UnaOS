# Review of exec-storage, 63922b7f0..dd5ff79b2

By reading only, by sha. Nothing was built or run. Paths are under `unaos/crates/kernel/src/` unless a full path is given.
What I say of the AHCI, ATA and NVMe texts, and of other systems' drivers, is from memory. No specification was open.

## Verdict

**NO, not at this sha.** One line moved in this delta (finding 1) most likely makes every SATA reset fail on real hardware. QEMU does not show it.
The MacBook's internal disk is SATA. By reading, data is not put at risk by it: the disk gives errors, the root becomes read-only, then the disk
is closed. But one lost command would end the session, which is the thing this branch exists to stop.

With finding 1 cured (move one line back) and read again, my answer would be yes, with finding 2 cured soon after.

Warn the person, also after the cure:
- Have a backup of the internal disk. None of this has met a real drive, nor one that was truly stuck.
- A save can fail where it did not before. If a message says saving is paused or storage is read-only, copy open work to another disk and restart.
- Still true: `fsync` in a Linux program sends no flush to the disk (docs/dev/QUEUE.md FSYNCFLUSH, from the earlier review; not read again).
- If the installer says the disk did not confirm, do not start from it. The machine will still offer it as a start disk (finding 3).

## 1. The earlier findings

| # | Earlier | Now |
|---|---|---|
| 1 | MEDIUM, a reset has 3 s and is restarted | **Partly.** NVMe: cured (`drivers/nvme.rs:477-524`). AHCI: the logic is right (`drivers/ahci.rs:614-660`), but finding 1 below stops it on metal. For the root, finding 2 below makes the long time useless |
| 2 | MEDIUM, bound per command; waiters spin | **Mostly.** One bound per save (`drivers/diskcmd.rs:126-188`). The wait is before the mask and gives the core away (`fs/unafs.rs:1048`, `video/renderwedge.rs:220-237`). A caller that comes in masked, which every system call is, still spins |
| 3 | MEDIUM, a flush answered with an error | **Cured.** `drivers/ahci.rs:533-537`, `drivers/nvme.rs:375-379`. One narrow rest on NVMe (finding 7) |
| 4 | LOW, a drive that restarts itself | **Cured for AHCI in the logic** (`drivers/ahci.rs:508-512`, `:775`), but it goes through the reset of finding 1. NVMe notices it only by a command that gets no answer |
| 5 | LOW, "same disk" could be skipped | **Cured.** `asked()` keeps the IDENTIFY as a step (`drivers/ahci.rs:652-669`) |
| 6 | LOW, the installer ignores the flush | **Cured as a verdict** (`install/selfinstall.rs`, `hold.saved()`); see finding 3 |
| 7 | LOW, words | **Cured** (`drivers/block.rs:6178-6183`, LEDGER SR10860) |

## 2. New findings

### 1. HIGH. The AHCI reset waits for "ready" before it clears the bit that holds "ready" back
`drivers/ahci.rs:631-641`. Introduced in 841831b6c.

At 40223f730 (lines 534, 539) and 63922b7f0 (lines 587, 592) `PxSERR` was cleared as soon as the link was up, and then the code waited for BSY
to clear. Now line 637 waits for `PxTFD` BSY=0 first, and line 640 clears `PxSERR` after it.

As I remember AHCI 1.3.1 (the notes on port start and port reset, 10.1.2 and 10.4.2): a COMRESET makes the drive send COMINIT, which sets
`PxSERR.DIAG.X` and makes the controller show BSY. **The controller does not put the drive's first status into `PxTFD` until software has cleared
`DIAG.X`.** The text says to write ones to `PxSERR` once DET is 3. Linux, FreeBSD, EDK2 and SeaBIOS, as I remember them, all clear it before they wait.

On a controller that keeps to this, line 637 never becomes true:
- each call waits 3 s and says "still busy after the reset"; `asked()` is never reached, so no later call clears the bit either;
- after 31 s the reset has failed: one strike. Three of them, about 93 s, and a healthy disk is closed until restart;
- the root is read-only well before that (finding 2);
- a drive that restarted by itself takes the same road.

QEMU does not model the rule, so every green run is silent about it. If I remember the rule wrongly, the old order costs nothing.
Cure: put lines 640-641 back between 633 and 634. The clear at `issue_once` line 743 stays. A test in QEMU cannot show this; only metal can.

### 2. MEDIUM. For the root, the 31 s are not reached: the volume goes read-only after about 14 s
`drivers/ahci.rs:570`, `:583` and `drivers/nvme.rs:419` answer Io while the reset is still inside its own time, though nothing was sent for that
caller. UnaFS counts it as the disk's error: `fs/unafs.rs:8228-8230`, three asks (`ERR_ASKS`, `:8055`) at steps of 1, 2 and 4 s.

By sum, with programs asking all the time: the save fails at about 3 s after the reset began. Its undo cannot read, so writes are paused. The disk
is asked again about 1, 3 and 8 s later, each ask costing up to 3 s. The third Io gives "Storage read-only ... until this computer is restarted". So
a drive that needs 20 s keeps its port open, but the person has to restart all the same.
The same rule meets a merely slow disk: six saves refused in a row by the 20 s bound close the volume too (`:8062`, `:8249`).
The test does not see it: its slow reset (7 s) uses raw reads, not saves.
Cure: answer Busy for `Back::Later` when the caller's own command was not sent, or let `writeheal` not count while `Health::resetting()`.

### 3. MEDIUM. A failed flush does not keep the disk from starting
`install/selfinstall.rs`: the partition table, then the start partition with `BOOTX64.EFI` and `kernel.elf`, then the UnaFS volume, and only then
`hold.saved()`. When that fails, the verdict is FAIL and the sentence is shown, both correct, but the disk stays bootable. A person who misses the
sentence, or whose machine restarts, can start from a half-saved disk. The `--beside` road is the same.
Cure: flush before the loader file is written, write it last, flush again; or, on failure, remove the start partition's entry (best effort).
A build with `ahci-write` and without `ahciroot` says `flush ok` although it asked nothing (`let saved = true`): it should say `not asked`.

### 4. MEDIUM, narrow. The bound can expire between "old file removed" and "new file written"
`fs/vfs.rs:4675-4704`. `put_file` is one save for the bound, but several transactions. When the swap does not apply, it unlinks, creates and
writes. When the time is used up after the unlink, the create is refused unsent, and the old file is gone. Before, a slow disk would have finished it.
The answer says so (`cut`) and the log too. `put_file_atomic` is not hit on UnaFS: it renames over the name.
Cure: before the unlink, ask that enough time is left (`save_over`), or let a save that has removed the old file run on. I did not trace which callers replace a person's file by `put_file`.

### 5. LOW. The four paths: see section 5

### 6. LOW. After one miss, a flush has 3.3 s for the next 30 s
`drivers/diskcmd.rs:92`, `:269`: 5,000 less a third. The same when 5 s of a save are left (`LAST_MS`, `:128`). A healthy drive with a full cache can need more. Then: miss, reset, loss counted, save failed, and the 30 s begin
again. The comment at `:127` wants to avoid this. Mostly older than this delta.

### 7. LOW. NVMe: the late answer of an abandoned flush is dropped unread
`drivers/nvme.rs:430-433`, `:440`. If the drawing task's flush got no answer in 100 ms and later answers with an error, `settle` calls the queue quiet
and counts no loss. AHCI is right here: it looks at the error bit and resets.

### 8. LOW. The drawing task gives up much sooner on a healthy slow root
`video/renderwedge.rs:113`, `:254`: 100 ms instead of 1,500, and then refused at once for 100 ms. The old comment names a legitimate hold of 666 ms. On
an SD card root, a frame may lack what it asked for, and the unlock of a locked root answers busy sooner (the key stays parked for another try, `fs/unafs.rs:4023`). On an SSD this should be rare.

## 3. The reset

- **31 s for AHCI: defensible.** As I remember it, AHCI gives no figure for the drive. ATA's hardware reset protocol lets device 0 wait up to 31 s for device 1, so a
  host must allow 31 s; the SATA text keeps that. EDK2 uses 16 s, and Linux tries 10, 10, 35, 5 s, with a new reset each time. So 31 s is the upper edge, not a
  usual value. The builder says honestly that the standard was not at hand. A second reset sooner might cure more drives; that is a choice, not a fault.
- **NVMe:** `CAP.TO` for stop and again for ready is what the text says.
- **Other callers meanwhile.** The one that has the disk waits 3 s at most for the reset, with preemption off, no driver lock held, but with the mount lock held
  if it came through UnaFS. Others spin for the loan for at most 1.5 s with preemption off, then get Busy. The drawing task gets Busy at once.
- **Overlap: no.** The loan has one holder; the reset state is changed only by it. After a holder's death the reset begins anew (`drivers/diskcmd.rs:364-370`), rightly.
- **Arithmetic.** I found no overflow. An idle gap longer than the reset's time is harmless: the wait looks once before it gives up. `port_start` has two waits
  of 500 ms outside the call's share, so a call may be about 1 s longer than said. Strikes count only failed resets, and any answer clears them.

## 4. The bound of a save

- **Carried through every command on SATA and NVMe:** data, first flush, root record, flush after it, and the undo's reads. The check is at the one door of each driver
  (`drivers/ahci.rs:1365`, `drivers/nvme.rs:594`), by task. Not in it: USB and SD, the installer, and a bind done on the `unafs-bind` task. More than 64 savers at once fall back to the bound per command.
- **It is 20 s beyond the fair time,** so a large file on a slow but steady disk has no fixed end. The LEDGER says so.
- **Expiry before the root record:** the root on disk is the old one. New blocks lie in space that the old tree calls free, so they harm nothing.
- **Expiry after the root record, before its flush:** either root may be on the disk. `flush_owed` and `armed` stay set (`unaos/libs/fs/unafs/src/fs.rs:2561-2580`). The settle flushes
  first, then reads the record and compares the digest of each block the commit wrote (`fs.rs:1094-1121`). If it cannot, it says Unknown and refuses changes. Both
  trees are whole, as the blocks were flushed before the record. This is by reading; no run cuts a save at that point.
- **"Saving may pause a second or more":** the undo reads the disk too and is refused by the same bound. Then every save on the root by any program is refused; reads go on. It is
  asked again after 1 s, 2 s, 4 s. A person sees a failed save, and after about 5 s the dialog "Saving is paused". The screen itself does not stop.

## 5. The four paths that can still spin on the root's lock

All four look, see the lock free, and then take it with an unbounded `MOUNT.lock()` and interrupts masked. The window is very short. If another task takes
the lock in it, the spin lasts as long as that task's one hold: usually milliseconds, on a sick disk up to about 20 s and more.

| Path | Who runs it | Effect |
|---|---|---|
| `force_remount`, `fs/unafs.rs:1242-1246` | logout (`fs/sysdisk.rs:112`), a replaced disk (`fs/mountcache.rs:379`, `:462`), tests. Here the wait itself is already inside the mask, so it spins without needing the short window: 1.5 s and more when a disk is stuck, then on in `lock()` | one core stands still |
| `lockowner_release`, `:3306-3312` | the core on which a task died holding the mount, after it forced the lock open. Only a taker in between makes it spin | one core stands still |
| `kb_bind_root`, `:4053-4058` | **the drawing task**, when a locked root is opened by password | **the screen can freeze** for that hold |
| `prebind_now`, `:5179-5184` | any unmasked task that finds no mount, the drawing task among them. It has the save ticket, so no save can hold the lock, only a short look or a read | a short stop |

The whole machine: a masked core does not switch tasks or serve its own interrupts. If it is the core that serves keyboard and USB, input stops too. I did not trace whether another core
can wait for an answer from it. Rating LOW: rare, ends by itself, no data at risk. Cure: the `try_lock` loop of `mount_look` (`:7416`) in all four.

Not named by the builder: `splitwrite::release_dead` (`:4592`, masked, bounded to 1.5 s); masked system calls (`video/renderwedge.rs:228-235`), whose bound of 1.5 s holds only while a single command has lasted
over 100 ms, so behind a save made of many shorter commands they spin until it ends.

## 6. Loss accounting

Per disk, not global: one `Health` for each AHCI port and one for NVMe (`drivers/diskcmd.rs:230-235`).

| Event | Where | Dirty | Lost |
|---|---|---|---|
| write about to be sent | `ahci.rs:513`, `nvme.rs:340` | set, before the command | - |
| write answered Ok | `ahci.rs:526`, `nvme.rs:368` | stays | - |
| flush answered Ok | `ahci.rs:528`, `nvme.rs:370` | cleared | stays |
| flush answered with an error | `ahci.rs:535`, `nvme.rs:377` | stays | +1 if dirty |
| flush without an answer | `ahci.rs:546`, `nvme.rs:348-362` | stays | +1 by the reset |
| any reset begins | `diskcmd.rs:320` | stays | +1 if dirty |
| reset goes on in a later call | `ahci.rs:614`, `nvme.rs:477` | - | not again |
| NVMe Abort took the command back | `nvme.rs:468-474` | stays | none, rightly |
| drive restarted (AHCI) | `ahci.rs:508`, `:775` | stays | +1 by the reset |
| drive restarted (NVMe) | only by no answer | stays | +1 by the reset |
| late flush answer in `settle` (NVMe) | `nvme.rs:430` | stays | **missed**, finding 7 |
| flush refused unsent, time used up | `ahci.rs:1365`, `nvme.rs:594` | stays | none; the caller gets an error |

- **Twice:** yes, a refused flush and then a reset count two, so two saves can fail for one event. The next good flush clears dirty, and each reader takes the new number as
  its own mark (`fs/unafs.rs:410-417`). A healthy disk does not answer Err for ever.
- **Cleared early:** no. `lost` is never lowered. Each reader keeps its own mark, so another program's good flush does not hide it.

## 7. XHCI-ASK.md

`drivers/xhci/mod.rs` is not in the delta: the same blob at 227eb2e6a, 63922b7f0 and dd5ff79b2 (f6183409e).

Diff 2 by reading: resets and port power cycles are counted when the stick was written since its last good flush, and the bit is set before the write. That cures the earlier remark. Left, LOW each:
- A flush that the stick **answers** with an error (`_ => Err(BotError::Stall)`) is not counted. That is the very rule this delta adds for SSDs. The next flush can say "passed" and be believed. One line.
- The bit of a slot is not cleared when the stick is pulled. A new stick in that slot can cause one false failed save. A stick that does not know the command never clears it, so each reset costs one failed save.

The sentence says what it costs, the one failed save included. It does not say that a save to a second stick can fail for the first; the text below it does.
`tests diskflush` failing at `usb_not_confirmed` until changed is stated.

## 8. Unsafe, interrupts, locks, tests

- No new `unsafe` that I object to: the added ones are the moved ring resets and reads of the driver's own pages. No allocation in an interrupt found.
- No driver lock is held over disk I/O. The mount lock is, as before.
- Tests: `draw` is stricter (150 ms, was 300). The FAT leg now repeats a round that began late, up to four times; it still fails when the barrier fails. Not a weakening.
- The save leg reads `ms <= 23000` and accepts only a failed save. No test cuts the save between the root record and its flush, resets under a save for longer than 7 s, or runs the installer's flush.

## 9. SINKDRAIN

`serial_ring.rs:2668-2791`. It puts 8 lines in the serial log's waiting ring, drains it as a shutdown does, and looks for all 8 in the last 1024 bytes of the USB serial cable's buffer. It tests the log, not the disk.
In `green-third-nvme` it read `staged=8 drained=10 on_cable=7`, nothing dropped. Two foreign lines stand between its fills and its end line in that log, one from UnaFS ("restarted on Busy") and one from `vfsroute`. They fit
the cause that the test names itself at `:2744`: other lines push the first fill out of the window. The same shape is in `red-lows-ahci`, from the second round, before this delta. Another machine line (B595, rmbp ledger) failed too.
So by reading this delta is not the cause. The storage code can add to the chance, because it prints lines at that moment. It has no bearing on data.

## Not read

The raw logs, except the SINKDRAIN lines. `drivers/sdhc.rs`. `fatswap_core`. Most of `tests.rs` and of the installer (GPT, clone, grow). `rawrote`, `splitread`. The USB recovery ladder's bodies. The aarch64 side. `fs/diskflush.rs` beyond a search.
Who calls `put_file` over a person's file. Whether a core waits for another in the memory code. The specifications: from memory only.
