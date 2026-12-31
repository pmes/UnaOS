# REVIEW: DESIGN-GROUPCOMMIT.md at c90903447

By reading only. Nothing was built, booted or tested. Lines are at `c90903447`. Kernel paths are under `unaos/crates/kernel/src/`;
`crate/` means `unaos/libs/fs/unafs/src/` (the task named `libs/fs/unafs/`, which does not exist in this commit). `§` = a section of the design.

## Verdict

**BUILD WITH NAMED CHANGES. Do not build §11 step 4 as written.** The promise (§1) and the order argument (§3) are sound: one tree, one root
flip. What is not sound is the assumption that only `txn_unwind` stands between today's code and a group. The kernel throws staged state away
in at least seven other places, readers of raw blocks do not know about it, and the crate's hold stops at 8 MiB.

The five changes without which it should not be built:
1. **Turn the default round.** Every write is durable unless its caller says `MayWait`, and only the Linux personality's calls say it (H1).
2. **Undo of one call is a condition of grouping, not a later option.** The "alternative" of §4 cannot be carried out (H2, H3).
3. **Every way staged state is discarded becomes one "group lost" event** that marks open files and closes the volume to writes (H3, H4).
4. **Reads and opens are made right for a staged tree first**, and shown with grouping off (H5, H6).
5. **Room for the group's own commit is held at call time** (H7), and memory for it (H8).

### Order of steps I would take

0. **Measure.** Split the 535 s: ops, blocks, the two barriers, reads under the lock. A figure per commit decides everything after this.
1. Name cache by folder (§9), after its access-row check. No change to what a power cut loses.
2. Make the tree readable while staged, grouping still off: H5, H6, the page cache's flag, the name and row caches. A test build that leaves a
   group open on purpose is the red probe.
3. The one "group lost" event and the once-per-open-file error (H3, H4), shown by injected faults.
4. Read-first operations, room reservation, and the per-call undo (H2, H7), in the crate, with the crash harness extended to groups.
5. The commit task, timer, bounds, and the doors. Every native write commits the open group first and then runs as today.
6. Grouping on for Linux `write`, `create`, `mkdir`, `unlink` only, on an internal SSD root. Rung 11 again. Then truncate, rename and set-times.
7. Native writers one at a time, only if a measurement asks for one. A USB or SD root stays at one commit per operation.

### The three points the author asked for first

- **§4 (undo):** the problem is real and larger than described. The proposal (savepoint) is needed; the recommended alternative is not
  workable, because nearly every call can fail late. See H2 and H3.
- **§2 (boot log):** make it **durable now**. It is written once in 4,096 ms already, so it costs about one commit per timer period, and that
  commit carries the group. "Ask for Durable at a fault line" fails in the case the log exists for. See H10.
- **§7 (page cache, clean mount):** the list is incomplete. `has_staged` and `ram_clean` do not name the worst reader (`splitread`, H5), and
  "readers do not wait" is not true of today's code (H9).

## HIGH

**H1. The default is the unsafe way round, and the table shows why.** §2 "a changing call may wait, unless its caller says `Durable`".
A writer nobody listed then loses durability in silence. The list already has gaps and one wrong row:
- `fs/geodew.rs` is classed "an index, rebuilt". It is the **backup and restore of a person's home** (module text lines 5-7; `Bound::run` :87-88
  writes the root). A restore that says "done" can lose its end.
- `fs/trash.rs` is not in the table (move to Trash, restore, Empty, the index: :154-166, :225-258).
- `fs/openobj.rs:207` -> `vfs::native_orphans_free` (`fs/vfs.rs:6035`), `fs/unafs.rs:7581` `batch_write`, and `native_acl_clear_if` / `_r`
  (`fs/unafs.rs:1597`, :1624) are not named; the ACL row names only the write half.
- Callers that change the volume through plain `with_unafs`, so a grep of `with_unafs_write` misses them: the key slot (`fs/users.rs:4091`,
  :4149), version restore (`fs/unafs.rs:4395`, :7992), snapshots (`shell.rs:7940`, :7957), the name index (`fs/nameindex.rs:78`).
- `MountTable::put_file` is a save too (`fs/pathauth.rs:1218`, `sonde.rs:828`, `video/panicscreen.rs:379`) and is not among the doors.
- Rows marked "now" whose last step is not at a door: the Bluetooth bond's `set_attr` calls come after its `put_store_atomic`
  (`drivers/ehci/bthid.rs:2489-2504`); accounts, homes and app installs are likewise several calls.

*Change:* default durable; a `MayWait` mark passed only from `arch/x86_64/linuxabi/`. This gives nearly all of the gain (the 535 s are Linux calls)
and a missed native writer is then slow, not lossy. A several-step native verb gets one "commit" at its end.

**H2. The recommended alternative of §4 cannot be carried out.** "Before a call that may fail late, commit what is staged" needs a list of
such calls. By reading, almost every changing call can fail after its first change:
- `write_data_inner` allocates and reads old blocks in the same loop (`crate/fs.rs:3564-3586`), so a read error on block 5 comes after four changes;
- `allocate`, `incref` and `decref` may read a leaf of the refcount map (`crate/refmap.rs:443`, :519, :533);
- `hold_block` and `begin_write` can be refused memory (`crate/fs.rs:822`, :830; `refmap.rs:461`);
- the kernel's `create` is two crate calls, `create_file` then the owner row (`fs/vfs.rs:2306-2325`).

So the rule either commits before every call, which is today, or it misses cases and undoes answered calls. The count proposed for step 5 would
measure the first.
The savepoint has a history the design does not mention: an entry-snapshot restore was **tried and rejected** (`crate/fs.rs:5881-5889`), because
restoring an entry state that already held an earlier failed write's residue could hand out live blocks. A playback list is safe only if every
failure is played back, so that no residue ever exists. That condition has to be stated and tested.
*Change:* (a) each grouped verb does its reads and loads its map leaves **before** its first change; (b) room and memory are reserved then (H7, H8);
(c) what still fails is undone by a playback list covering `imap`, its length, `imap_undo`, `imap_tree.dirty`, the refcount pages, `free` and `hint`,
`fresh_held`, `fresh_nodes`, blocks already spilled, `written`, `rocompat`, `last`, the version ring and the txn counters; (d) if playback itself
fails, the group is lost and H4 applies.

**H3. `txn_unwind` is one of at least eight ways an open group is thrown away.** Each is right today because nothing answered is staged:

| Where | What sets it off | What a person sees in a group |
|---|---|---|
| `crate/fs.rs:3054-3059` `txn_guard` | any verb's error after a change, `NoSpace` included | one program's full-disk error removes others' files |
| `crate/fs.rs:2851-2854` `stage_inner` | no memory or no room while staging | the whole group goes at commit time |
| `fs/unafs.rs:4278-4287` `publish_free` | **any** failed write, replace or rename-over asks for a mount discard | as above, one layer up |
| `fs/vfs.rs:2117`, :2593, :6024; `fs/unafs.rs:1387`, :7592 | a failed truncate, `set_attrs`, rename over an open file, ACL row, batch | as above |
| `fs/unafs.rs:978`, :999-1018 | a **busy read**: `!clean` marks the mount stale | a `stat` that met a busy disk loses 5 s of work, and the call then succeeds |
| `fs/unafs.rs:4752-4759` (`STALE_ASK`) | the second hold answered Busy | group gone, only the committer hears |
| `fs/unafs.rs:4589-4613`, :5020-5025 | a task dies holding the ticket or the lock: the mount is leaked | one crashed program loses everybody's last 5 s |
| `fs/unafs.rs:1241-1245` `force_remount`; `crate/fs.rs:6544-6550` | disk swap (`fs/mountcache.rs:379`, :462), log out from a non-system root (`fs/sysdisk.rs:112`) | `Drop` only flushes the device; staged data goes |

The busy read is the worst: it needs no fault at all. `close_writes` (`crate/fs.rs:6184`) is one more.
§8 says a commit task makes the ticket "no longer a program's". The operation still runs in the program's task under MOUNT, so the death case stays.
*Change:* a table of these in the design, each with its new answer. While a group is open, `Busy` is waited out at the device call and never by reload.
`force_remount` and log out commit first, or report the loss. Everything left over goes to the single event of H4.

**H4. After a lost group, an open descriptor can write into another person's file.** §5 closes the volume to writes only when the *commit* fails.
After any other row of H3 the mount reloads and goes on. `adopt` puts the inode map back to its committed length (`crate/fs.rs:6037-6048`), and new ids
come from that length, so ids given out in the lost group are given again. An open file is held by id alone, and its mount identity is a
constant (`fs/openobj.rs:215-217`, `inst: 0`). `native_obj_open` refuses a staged mount for this very reason: "a bound id always names a committed
inode" (`fs/vfs.rs:5830-5838`), and grouping must drop that refusal (H6).
*Scene:* program A creates `a.o` (id 900) and keeps it open; the group is lost; person B's program creates `notes` and gets id 900; A's next write
lands in it. The ACL is asked again only while the object is named, and both files may be the same person's.
Tables outside the tree are not put back either: `openobj` states `Gone` and `Orphan` (`fs/vfs.rs:2527`, :5981), the "one version" marks.
*Change:* every loss of a non-empty group sets the volume read-only until a real remount, marks every pin changed or bound since the last commit as dead
(`EIO`), and never gives an id out twice in a boot (keep a high-water mark over reloads).

**H5. A native read of a file in an open group returns old disk bytes.** `splitread::try_split` plans from `read_inode`, which does see held blocks, then
reads the extents **straight from the disk** without `read_held` (`fs/unafs.rs:3556-3573`, `read_extents` :3598). Its check is the root generation and the
mount epoch (:3576), and neither moves while changes are staged. It answers Ok. The bytes are whatever was in those free blocks before, possibly
a deleted file of someone else's. `NativeBackend::read` goes this way (`fs/vfs.rs:2234-2235`).
*Scene:* `put_swapped` writes `x.new` and reads it back (`fs/vfs.rs:4763-4771`, :4818). With the write staged the compare fails, so **every settings
save and every new document save answers an error**. §7 says readers look in the held blocks first "by reading"; this one does not.
*Change:* the plan takes held copies under the lock, or a file with held blocks is read whole under the lock; the check adds the file's change
number. This path must be on the §7 list by name.

**H6. Opening any file fails while a group is open.** `native_obj_open` answers `Backend("staged")` when anything is staged (`fs/vfs.rs:5836-5838`); `open_obj`
tries 5,000 yields and then answers an I/O error (`fs/openobj.rs:260-267`). `open(O_CREAT)` is `create` and then `open_obj`
(`arch/x86_64/linuxabi/sys.rs:416-419`), so each new file would wait for the timer or fail.
The caches turn off at the same moment: `pages::root()` is `None` while staged (`linuxabi/pages.rs:78-80`), so the name cache serves nothing
(`names.rs:52-54`), and the owner-row cache is neither read nor filled (`fs/unafs.rs:7156-7171`). Grouping without steps 1 and 2 would be **slower** than today.
*Change:* name these three in the design as conditions of grouping. Dropping the refusal needs H4's rule on ids first.

**H7. Room: today's reserve does not protect a group, and an answered call can meet "no space" at the commit.**
- `allocate_data` compares the reserve with the *current* free count (`crate/refmap.rs:479-485`, :588). Blocks freed in the group count as free there, but they
  cannot be given out until the flip (:452-453). One `rm` of a big file followed by writes lets data spend the metadata reserve.
- The commit allocates for both maps (`crate/fs.rs:2685-2700`); a refusal there unwinds the group after every call answered Ok.
- `rm big; cp new` on a nearly full disk works today, since the `rm` has committed. In a group it answers `ENOSPC`.
- `nospace_room` makes room from permitted versions only when nothing is staged (`crate/fs.rs:3686-3692`), so that path goes silently.

*Change:* count allocatable blocks (free in **both** views); at call time charge the operation plus the worst case of the commit's map blocks; keep a part
of the reserve for the commit alone. When the charge does not fit: commit the group, then try once more, then `ENOSPC`. Near the reserve, one
commit per operation.

**H8. The 32 MiB threshold does not fit the code or the heap, and low memory loses the group.**
- The hold stops at `FRESH_HOLD_MAX` = 2,048 blocks = **8 MiB** (`crate/fs.rs:731`). After it, each block is written alone, under the volume's lock (:816-819).
  A group would never reach 32 MiB; from 8 MiB on it would be slow and hold the lock.
- Chunking of long writes is off when anything is staged (:3638), so "the chunks stay" (§6) is not so inside a group.
- The hold is a list searched from the front for every block read, written or freed (:718, :815, :846). At 8,192 entries that cost is paid by each
  operation; 100,000 small creates would feel it most.
- The stage **copies** every held block (:2649-2656). 32 MiB held is 64 MiB at commit, out of an x86 heap of 256 MiB (`allocator.rs:40`). A refused
  allocation there ends in `txn_unwind` (:2851). So low memory, the case where a commit is asked for, is the case where the commit destroys the data.

*Change:* start at 4 to 8 MiB; hold blocks in a map keyed by block; the stage takes the blocks over (moves or shares them) instead of copying; what the
commit needs is reserved when the blocks are staged. Bound operations and dirty map leaves as well as bytes.

**H9. Readers wait for the whole commit, and give up after 1.5 s.** §7 step 1 says "readers do not". Today every attempt, a read included, restarts while
another task holds the ticket (`fs/unafs.rs:936`, :1053), for at most `TICKET_BOUND_MS` = 1,500 ms, and then answers `Busy`. Commits are short now, so it
rarely shows. A 32 MiB group is about 1 s at 32 MB/s, and more than 3 s at 10 MB/s: a Linux call waits (`diskwait`, 30 s), but native callers get
`Busy`, and the desktop shows folders that will not open.
*Change:* reads pass while the write phase runs: the staged blocks are kept in `fresh_held` until the flip, so they can be read. Only the stage and the
flip exclude them. The size of a group follows the disk's measured speed (aim at 200 ms), not a fixed 32 MiB. Writers over the bound wait, as designed.

**H10. The boot log must be durable now (§2, the row to judge first).** The hang, the masked spin or the watchdog that ends a boot does not run the line that
would ask for `Durable`, and a stuck holder of the volume's lock would refuse it. The log is flushed every `FLUSH_MS` = 4,096 ms by its own
worker (`fs/bootlog.rs:35`, :131-147), so a wait would make its age up to about 9 s, where it is about 4 s today.
*Change:* durable at each flush. It commits the open group along with it, at nearly the timer's own pace. The same rule covers `bootwit`, `selfdiag`, the
panic record, installer progress and any rerun mark: **a file whose purpose is to be read after a crash is durable now, with no exceptions.**

**H11. Restart and shut down: the group must be committed at the last write, on every path.** The boot witness is written **after** `prelude`
(`power.rs:59-60`, :69-72), and `prelude` closes windows after its own flush (:343-346), so a commit placed in `prelude` misses both. The desktop's own path
is `prelude` and then `crystal_restart` / `crystal_shutdown` (`video/crystal.rs:683`, :701). When a program hangs, all writing is skipped on purpose (`hung()`,
:338-363): a person who then presses Restart loses the open group. The low-battery shut-down exists only with the feature `lowbat_shutdown`
(`video/powerui.rs:178-184`).
*Change:* commit in one function called last before the firmware on all paths; a bounded try even when `hung()`, because the group may hold work of others;
log out always commits, so that state is usually empty.

## MEDIUM

**M1. §3, truncate then write in place.** The timer can fire between `open(O_TRUNC)` and the write. Today the empty file lasts milliseconds; in a group
an unlucky cut leaves it empty on the disk for up to N more. Kept versions soften it on x86. *Change:* when a file that had contents was cut to 0 and is
still open for writing, close asks for a commit, or the timer waits once for the close. Rename-over itself is sound: I found no order in which the
new name shows empty or old contents, because one tree is written.

**M2. §5, who is told.** "Every open file changed" misses files already closed, and names: a lost `rename`, `unlink` or `mkdir` belongs to no open file.
*Change:* also mark open descriptors of the folders concerned; a per-volume error count that any later `fsync` or `syncfs` on that volume compares, as
`diskflush::run_since` does for a reset disk (`fs/diskflush.rs`, `linuxabi/sys.rs:1065-1090`). An `fsync` on a descriptor opened after the loss should
hear it once too, since the program that opens again is often the one that wrote.

**M3. §2, `fsync` commits the whole group.** That is right, and simpler than a subset: folder entry, rename and parent chain come along, and `fsync` on a
folder needs nothing extra. The design does not say it, nor give the cost. A program that syncs each write pays for everyone's data each time.
*Change:* say it; calls that arrive while a commit runs share the **next** one (numbered commits: wait until number k is down); a small group is flushed by
the caller's number and never twice.

**M4. §2, `O_SYNC` / `O_DSYNC`.** By reading, the open keeps only `O_NONBLOCK | O_APPEND` (`linuxabi/sys.rs:359`), and I found no other use of the flag. Today that is
harmless; with grouping it is a broken promise. It has to be built, including through `fcntl` and `sync_file_range` answers.

**M5. §6-§7, plain `with_unafs` writers commit the open group whole, under the lock.** Autocommit is on there, so a key-slot write, a name-index step or a version
restore writes the entire group block by block in one hold (`crate/fs.rs:2610-2624`), masked. That is a long freeze of the pointer. *Change:* move them to the split
path, or commit the group first.

**M6. Snapshots leave out the open group.** `snapshot_create` pins `self.root`, the *committed* tree, on the stated ground that nothing is in flight between calls
(`crate/fs.rs:5845-5849`). A person who saves by a Linux tool and then takes a snapshot gets one without the last seconds. *Change:* commit first. The same check
is owed for `snapshot_drop`, grow, key-slot rewrite and `fsck(true)`.

**M7. Panic.** `panicscreen` writes through the live mount (`video/panicscreen.rs:341-391`), so its "now" would also commit the open group out of the memory of a kernel that
has just failed. If the commit task holds the ticket at that moment, the panic log gets `Busy` and is not written. *Change:* on a panic the open group is dropped by
a reload and only the record is written. That is within the promise (at most N lost) and safer than landing doubtful blocks.

**M8. Timer.** The design names neither the clock nor what happens when the task is starved. *Change:* use the TSC milliseconds (`arch::ms`), never wall time; every
changing call also checks the group's age and commits by itself past 2N; commit on entry to `sleep_request` and on lid close; below the 10 % battery notice
use one commit per operation.

**M9. USB, SD and removable roots.** Sticks other than the root are not on this path, so eject keeps its meaning. A **root** on a stick is: its flush only orders
(`IssueOrderOnly`, §12), and a pull while a group is open goes through `mountcache` and drops it. *Change:* one commit per operation there, not a smaller threshold.

**M10. `writeheal` counts on one commit per call.** `durable` is read as "this call flipped a root" (`fs/unafs.rs:975-978`) and drives the retry rule (:999), the count of refused
writes (:8233-8240) and "Saving works again" (`prove` needs `ram_clean`, :8187). In a group `durable` is nearly always false: a busy call would be run again although
it may have staged its change. *Change:* a second fact, "this call staged", taken from the crate's epoch.

**M11. Move across disks.** The row is right. The commit must be of the **destination** disk, with its real flush, before the source is deleted, and a stick that
answers only `Sent` does not give it. Say so to the person or keep the source in the Trash.

## LOW

- **L1.** §12: `window2.rs:155-176` writes a 20 MiB test program and removes it: a test, no row needed. `sonde.rs:815-836` writes one camera capture `/probe-<n>.prb` by `put_file`,
  asked for by a person: durable at its end.
- **L2.** `CHANGES_MOST` = 16,384 (`crate/fs.rs:480`, :2273): past that many changed files the whole page and name memory is dropped. A long build passes it.
- **L3.** §8 file times: the mark is in the root record (`crate/fs.rs:2757`), so it is in the same tree as asked. After a reload the RAM keeps the higher mark (:6039). That is
  safe; the design should say it is meant.
- **L4.** §2's cost figure (about 530 commits) counts the timer only. The boot log, `fsync` and the bounds add to it.
- **L5.** `sync` says only "a disk did not say its data is saved" in the log. Lost staged data deserves its own line.
- **L6.** The keychain (`fs/holocron.rs`) and the accounts table are on a FAT volume, and the clipboard is in memory only: none is affected. The design should state this, since
  readers will ask.

## The questions A to L, in short

- **A.** Not complete; one wrong class (backup and restore). H1. With the default turned round the list stops being a safety matter.
- **B.** H2, H3, H4. The simpler rule offered in the task (check and reserve at call time, so that only I/O can fail, and an I/O failure closes the volume) is the right frame,
  with one addition: do the reads first. Without that, one unreadable sector in one old file closes the volume for everybody.
- **C.** Not answered by the design. H7. A reserve exists (2 %, 64 to 4,096 blocks, `crate/refmap.rs:69-83`), but it is counted wrongly for a group.
- **D.** Whole group: right. M3, M4.
- **E.** Sound, with M1 beside it.
- **F.** H9, M5. A task as committer is right. The yield between disk commands is only useful if readers are let through meanwhile.
- **G.** H8. Reclaim must **ask** the commit task and not run the commit itself.
- **H.** M8, M9, H11.
- **I.** H10, M7.
- **J.** H5, H6, M6, M10. A mount after a crash sees an ordinary commit. I found nothing in the mount or in `fsck` that needs one operation per commit; `fsck(false)` on a mount with
  staged changes is not looked at by the design (open question 4).
- **L.** Next section.

## Is the gain real?

- 535 s over 22,280 commits is **24 ms each as an upper bound**, since it includes path walks, access rows and data that grouping keeps. The design says so; no figure for the commit
  alone exists yet.
- The most grouping can take is 535 of 2,657 s, 20 % of the rung. The name cache by folder can take at most 103 s, 4 %, and part of `open`. The rest of the rung is elsewhere.
- **Grouping the pieces of one `write` call** gains little: a piece is 256 KiB (`linuxabi/sys.rs:1490`), and most writes of a compiler are smaller than one.
- **Only Linux calls** gets nearly all of it with much less risk. This is the change to choose (H1).
- **Dropping the flush after the root** looks cheap, and is not free: `settle_flush` (`crate/fs.rs:6213`) then pays it at the next commit, unless the allocator also holds back the
  blocks freed by the last commit. Worth a measurement in step 0. It has no undo problem at all, and loses only the last operations.
- The new costs (list search, stage copy, caches that turn off) can eat the gain. Rung 11 must be run with each step.

## K. Probes missing from §10

1. Cut at every block write, root write **and flush** of a group with every verb in it, with a write-back cache. `replace_harness.rs` has the cache and the faults; its driver has the
   shape of one split operation, so groups are new work. Judge against the list of tree states, one per commit.
2. Each row of H3 with an earlier answered call in the group: busy read, `ENOSPC` write, failed truncate, failed `set_attrs`, a task killed in the call, `force_remount`.
3. No memory at every allocation of the stage.
4. Lost group, then a new create: the old descriptor gets `EIO` and the new file is untouched (H4).
5. `NativeBackend::read`, `put_store_atomic` and `open(O_CREAT)` with a group held open (H5, H6).
6. Full disk: `rm` big then write; data to the reserve and then unlink; the commit never answers `NoSpace` after an Ok.
7. 100,000 small creates, in one folder and in many: memory, time per create, the longest hold.
8. Chains: `a`->`b`->`c`, a rename over an open file, truncate-write-close with the timer in between (M1).
9. Two writers, one syncing each write: what the other one waits; and ten syncing at once: the number of commits.
10. A reader's longest wait during a full group on a slow disk (inject 10 MB/s): below 50 ms, and never `Busy`.
11. The timer task held off for 30 s; the wall clock set back and forward; lid close.
12. Pull of a USB root with a group open, and the same stick put back.
13. A hang with interrupts off: the boot log is no older than its own period. A panic with a group open, and with the commit task writing.
14. `O_SYNC`, `O_DSYNC`, `msync`, folder `fsync`, each cut right after the answer.
15. A snapshot, a version restore and a key-slot write with a group open.
16. Restart while a program hangs, and the desktop's own restart path.

## From memory, about other systems (not looked up)

- **ext4:** operations join a running transaction, committed every 5 s or on `fsync`. A handle reserves journal credits **before** it changes anything, so running out is found at the start. An
  error in the middle of metadata work aborts the journal; the usual setting then makes the volume read-only. There is no undo of one operation. Delayed data reserves space at write time.
  A heuristic forces data out for rename-over and for truncate-then-close.
- **XFS:** log space and blocks are reserved at the start. Cancelling a clean transaction is harmless; cancelling one that has changed something shuts the file system down.
- **btrfs:** the nearest relative (copy-on-write, a commit about every 30 s). Space is reserved per operation; an error after changes aborts the whole transaction and turns the volume read-only.
  `fsync` has its own log tree, so that it need not commit everything.
- **ZFS:** transaction groups of about 5 s, three in different stages at once. An operation declares its holds, is assigned to a group or refused there, and after that may not fail. A separate log serves
  synchronous writes. A small part of the pool is kept back so that frees work on a full pool. I/O failure suspends the pool.
- **APFS:** copy-on-write with checkpoints; ordinary `fsync` there does not promise the platter, a stronger call does. I am least sure of this one.

The common rule is: **reserve first, then an operation may not fail; if it does, stop the volume at the last good root.** None that I remember plays back one operation inside a shared group.
That supports read-first and reservation as the main cure, with the playback list as the smaller part.

## Open questions for the author

1. What does one commit cost on rung 11, split into blocks, first barrier, root and second barrier?
2. How many of the 22,280 were `create`, `write`, `unlink`? If creates lead, is grouping of creates alone enough for a first round?
3. Is a playback list truly smaller than making the seven Linux verbs read-first with no failure after the first change?
4. What should `fsck(false)`, `df` and the free figure on the bar show while a group is open?
5. After a lost group, is read-only until a restart acceptable on a machine whose root is that volume, or is a remount with all old descriptors dead wanted?
6. aarch64 has no ticket and a 48 MiB heap (`allocator.rs:42`). The crate's changes (H7, the undo) reach it even with grouping off: who runs its tests?
