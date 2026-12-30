REVIEW: PASS WITH CONDITIONS

exec-kernelhangs, 66d278c8a..0c22c655d, read by sha. Nothing was built or run. Test results quoted here are the
branch's own (docs/dev/evidence/wave36-local/kernelhangs/).

U = unaos/libs/fs/unafs/src/fs.rs, F = unaos/crates/kernel/src/fs/unafs.rs, B = unaos/crates/kernel/src/drivers/block.rs,
L = unaos/crates/kernel/src/arch/x86_64/linuxabi.

Fit to close: yes, once conditions A and B below are in. Both are small, and neither needs another review round.

## Findings, worst first

### A. madvise drops a live program's changes when no save can land (new in 08c1d2740)

- Where: L/vm.rs:1037 calls `may_go` (L/vm.rs:665). When every miss is `Miss::Gone`, `may_go` answers true and
  L/vm.rs:1041-1045 drops the pages.
- What goes wrong: unlike munmap or execve, madvise(DONTNEED/FREE) leaves the mapping in place and the program running.
  The call answers 0, and the next touch reads the OLD bytes back from the file. If the medium is gone, the touch gets no
  bytes and the program is stopped. At 66d278c8a the call answered EIO and kept the pages.
  The read-only notice (F:6950) tells the person to copy files to another disk. A program that still held its changes
  could have done that; after this call it cannot.
- My condition 3 last round listed munmap, MAP_FIXED, mremap and execve. It did not list madvise.
- Smallest fix: at L/vm.rs:1037 use `writeback(addr, end, Some(&mut Wait::new())).is_all()`, as msync does at :1061.
  Add one `tests maphome` leg: denied, then madvise = -5, kept = 3.

### B. One munmap over a short disk error can make the whole volume read-only

- Where: L/vm.rs:645 goes on to the next page after `Miss::Disk`. Each page is its own save. F:6909 counts six refused
  saves in a row (FAIL_MAX, F:6767) with no regard to time.
- What goes wrong: a mapping with six or more changed pages spends all six counts inside one system call. An error that
  lasts a moment then latches the volume until a restart. With `Miss::of` (L/filewait.rs:45) every later try is `Gone`, so
  the program's next munmap lets the pages go. A passing error becomes lost changes.
- The counting was there at 66d278c8a and I missed it. Condition 3's change is what now makes it lose data.
- Smallest fix: at F:6909 count at most one refusal a second (keep the time of the last one counted). Stopping at the
  first `Miss::Disk` in L/vm.rs:645 is the other way, but at a program's exit it would give up pages that could be saved.

### C. A flush that stays BUSY for long holds every save, and no notice says so (queue)

- Where: U:3611, F:6904-6920. A busy `settle_flush` leaves the mount open, so STATE stays OPEN and "Saving is paused" is
  never owed. Each save answers busy, or waits up to 30 s and then answers busy.
- The data is safe. Only the program that tried to save says anything. A flush refused with an ERROR is different: each
  save counts (F:374, `writeheal::refused`) and the sixth gives "Storage read-only".
- Smallest fix: in `after`, treat "not closed, busy, and `!flush_settled()`" for more than SAY_AFTER_MS as PAUSED for the
  notice only.

### D. Small (queue)

1. F:308: `unsure` is not limited to the mount's own disk, though `refused` is (F:6788). An installer's failed root write
   on another disk can make one busy native call answer its error in place of running again. Pass the handle.
2. F:6950 "A restart checks it": a mount reads the root record and the maps (U:830). Every `fsck` call I found is in a
   fixture, the installer or the grow test. "until this computer is restarted" is the true sentence.
3. F:2878 says these blocks are "fresh blocks no root reaches yet". Block 0 (key slot, superblock: U:1246, U:1264, U:1199)
   takes the same path. Writing it again is harmless, but a Busy answer there does not mean "nothing written". Correct the
   comment.
4. F:6866-6867: the probe save clears its own TXN_BUSY. If its unwind then finds the port busy, F:6917 prints "answered
   an error" for a busy disk. Log line only.
5. F:6804: the doc line of `shut` now sits on `latched`.

## The seven conditions

1. Flush owed: BUILT. Set before the root write (U:1450), cleared only by an answered flush (U:1473, U:3614). Asked for at
   every write's gate (U:3607) and again before a commit or a stage writes (U:1329). A fresh mount owes one (U:811). Host
   test write_recovers.rs:257, both with and without a remount; the evidence shows it red with "the file is a mixture".
2. Write-back stops: BUILT. Later pages in the same mapping at L/vm.rs:640-649, later mappings at :612. `gc` asks once a
   pass (L/proc.rs:154). DIRTY goes back on each page not saved (:649).
3. Permanent refusals: BUILT, with finding A. `Miss` at L/filewait.rs:32. A full disk is `Backend("nospace")`, so `Disk`,
   and is kept. Pulled or changed medium is `gone` (fs/openobj.rs:410, :418).
4. Ungated paths: BUILT. U:3665, U:3716, U:3745, U:4745. `txn_unwind` no longer opens a closed mount (U:3508). Host test
   write_recovers.rs:296.
5. Reload errors: BUILT. Third failed ask latches (F:6889); a first failure is always a pause (F:6917).
6. Busy after a landed sector: BUILT. `BusyLanded` (B:54, B:6037) counts toward no limit (F:6788) and is not run again
   (F:864). The racy read of TXN_BUSY at the old F:359 is gone. FAT maps it to Io (fs/fat.rs:846).
7. "File not saved": BUILT. Posted only while the owner's session is at the screen, asked again after posting
   (L/vm.rs:723-738). Log Out takes it down (fs/users.rs:1019).

Sentences: "Saving works again" now follows a landed save with its flush answered (F:6849, F:6863).

## The questions

(a) Between the refused flush and `settle_flush` I found no path that writes over the old tree.
- Every public change goes through `txn_guard` (U:1618), or the gates at U:2581 and U:3446, or the four in condition 4.
  Key-slot writes are gated too (U:1236, U:1260).
- Version trimming runs inside a gated write. A drain that follows a drop whose flush was refused is not reached, because
  the drop answers the error first (U:3647).
- The split write phase runs only after a stage, which settles first. The retry (F:6882) only reads. `reclaim_drain` at
  mount settles first (U:3745).
- Freeing in RAM alone can happen; nothing reaches the disk from it.
- A long refusal: all writes are held. An error is said at the sixth; busy is not said (finding C).

(b) The probe save (F:6857) does change the volume, by very little.
- With nothing staged a commit writes no map blocks. It writes one 512-byte root record with generation + 1 in the other
  slot (U:1433), with its flushes. No version, no mtime, no file is touched.
- It runs only after a notice was shown and the volume has opened again, at most once a second, only when some call enters
  the volume, and it stops at the first success. It is not a standing once-a-second write.
- If the flush is what fails, the next probe asks the flush first and writes no root. Refused probes count toward the six,
  so a failing disk ends it. It never runs over staged work (`ram_clean`, F:6859).

(c) On a latched volume the pages go although a remount could save them, but a remount in the same boot is rare.
- Discards are held back while the mount is closed (F:861, F:883, F:4311). What I found left is a dead task's mount being
  leaked (F:4147, F:4534, F:2918). Otherwise only a restart opens the volume, and the program's memory does not survive one.
- For munmap, a map over the pages, mremap and execve this is right, and the person is told. For madvise it is not
  (finding A). Finding B is how a volume can latch too easily.

(d) After `BusyLanded` on the root record RAM is made to match the disk.
- The unwind reads the root again (U:1281, U:1538), with the read-ahead window dropped (F:309). If the new root is there,
  RAM takes it and the commit is counted (U:1289).
- If that read is refused too, the mount closes on the previous saved tree. Its blocks cannot be reused, because nothing
  is allocated while closed, and the later reopen reads the root afresh (U:3562). The flush stays owed throughout.
- The caller hears an error for a save that may have landed. That is the honest answer.

(e) New regressions: finding A only. B is older. The new error variant has an arm or a catch-all in each match I read
(FAT, exFAT through its own arm for Busy, both installers, PTP).

## Fixture order

The NLEPLAN change (video/vplay.rs, `nleplan_fixture`) acts only with no Player open, and only in the fixture. 9cbbb9650 has
not been run; the only NLEPLAN result on record for this branch's new code is a FAIL. The lane is owed in QUEUE as
NLEPLANORDER. ZOOM is queued as ZOOMPIXEL, with a cause given "by reading, not shown". Neither holds the merge in my view, as
long as both stay in the queue.

Not run by the branch's own account: metal, a kill or a Log Out during the wait, the 30 s bound, a FAT root, the notices on
the glass, a disk busy after a sector landed in the kernel.
