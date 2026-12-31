# Cold read of DESIGN-GROUPCOMMIT.md (advgroup)

Read at c90903447. Nothing booted; no source or test of the tree changed. "Design" = docs/dev/evidence/selfhost/DESIGN-GROUPCOMMIT.md.
Paths: `crate/` = unaos/libs/fs/unafs/src/, `k/` = unaos/crates/kernel/src/, `lnx/` = k/arch/x86_64/linuxabi/.
Marks: RUN (a host program against the present crate; `probe-main.rs.txt`, output `probe-output.txt`, P-numbers), MODEL (a kernel
rule copied into that program), READ (in code), PAPER (follows from the text).

## 0. Verdict

**Build it with named changes. Do not build it as written, and not in the written order.**

The core is sound: one tree in memory, one root flip. I cut 96 random groups at 3,052 places and got only the old tree or the
whole group. What fails is everything AROUND the flip. The kernel and the crate throw the in-memory tree away in many places,
because today it never holds anybody else's answered call. In a group, each such place silently removes calls answered Ok from the
MIDDLE of history, and later calls land on top. That gives the state the build must never see: a stamp that says "fresh" beside
an old output. It needs no power cut.

Must be in the design before code (finding numbers in brackets):
1. A savepoint per call FIRST. The recommended "commit before a call that may fail late" does not exist: every verb can [F1].
2. No road may drop the mount's memory while a group is staged: land it, undo one call, or declare the group failed [F2].
3. A failed group closes the volume to writes in EVERY case. Today it stays open in most [F3].
4. Readers and opens: two present checks mean "refuse all opens" and "read other files' old bytes" in a group [F4, F5].
5. Memory and blocks for the commit are set aside when a call is staged, not looked for at the commit [F6, F7].
6. "No room" commits the group and asks once more before it is answered [F7].
7. A rule for two volumes [F8], the missing durable doors [F9], and thresholds that can be reached [F10].

## 1. Can the "one whole past state" be one that NO sequence of completed calls ever produced?

**By the flip itself: no.** RUN P01: 96 groups of random create, write, truncate, rename-over, unlink and attribute calls (626 Ok), with and
without versions; cut after every write of the commit, and with random subsets of the writes before the barrier (a disk cache that
reorders). 3,052 cuts: 2,868 the state before the group, 184 the state after its last call, **0 anything else**. fsck clean each time, no
file time later than the volume's own mark, and fsck of the still open group clean too. So within one volume there is no half
rename, no size without data, no entry without its inode, no attribute without its file, no time ahead of contents.
The state shown is always "after call k", k being where a group ended.

**By the roads around the flip: yes, four ways.**

* **(a) A hole: calls taken out of the middle. The serious one.** Something undoes the open group; the calls in it were answered Ok;
  the system goes on; the next group lands. RUN P02, one scene each time: the compiler writes `tmp` and renames it over `lib.rlib`
  (Ok, and the new contents were read back); another program makes one call; cargo writes the stamp; the group lands; cut.

  | the other call | said to the programs | after the cut |
  |---|---|---|
  | P02a batch create of a name that exists | "exists", to its caller only | **lib OLD, stamp NEW** |
  | P02b drop of a snapshot that is not there | "not found", to its caller only | **lib OLD, stamp NEW** |
  | P02c a write past the free space | "no space", to its caller only | **lib OLD, stamp NEW** |
  | P02d a READ that met a busy disk (MODEL of k/fs/unafs.rs:978, 1017, 967) | nothing, to nobody | **lib OLD, stamp NEW** |
  | P02e the group's flush fails twice, then works | an error at the commit | **lib OLD, stamp NEW** |
  | P02f no memory at the stage | an error at the commit | **lib OLD, stamp NEW** |

  In all six the next group landed Ok, the mount stood `Settled` (open for writes) and fsck was clean: nothing later can find it. A
  build started again believes the old library is up to date.
* **(b) Half of one call.** A write over 4 MiB with nothing staged before it lands in chunks. RUN P14: a cut between two chunks of
  one 27 MiB write leaves a 4 MiB file. The file grows as a prefix, never torn. This is so today; POSIX allows it. Design §3's "never short"
  holds only because the rename comes after ALL chunks. Likewise `put_file` is a create and then 64 KiB writes (k/fs/vfs.rs:4706-4710, 4726), and the timer can
  fall between them. The design should say "a state between two calls of the file system", not "between two calls of a program".
* **(c) Bytes that arrive after their consequences.** Changed pages of a shared mapping go home at `munmap`, or after the
  process is gone (lnx/proc.rs:287-297: 50 ticks after the exit, and later while the disk is busy). A parent that saw the exit can
  have renamed the file and written its stamp in an earlier group. §3's "a later change can never be on the disk without an earlier one" is
  false for such a file: the name is there, the contents are zeros. So today, but the design states the opposite. READ; whether a program
  of the build renames before it unmaps, I do not know.
* **(d) Two volumes.** Each is a whole past state of its own, but not of the same moment [F8].

With F1, F2, F3 and F8 cured, the answer is "no" for calls on one volume.

## 2. The author's three questions

**(i) "A failed call undoes everything staged."** Right, and worse than §4 says. `txn_unwind` is reached from ordinary REFUSALS (P02a, P02b),
not only from errors. The alternative that §4 recommends cannot be built: RUN P13 failed each disk read of each verb once. All of
create, mkdir, write, truncate, replace, rename, rename-over, unlink, rmdir, set attribute, set times have reads whose failure undid the
earlier, answered call (1 of 6 up to 6 of 10). "Commit before a call that may fail late" is therefore "commit before every call": today. The savepoint is not step 5
but the first step, and §4's list of what it must restore is too short (F1).

**(ii) "The boot log would miss its last 5 seconds."** It misses 4.1 s today: the log is written every `FLUSH_MS` = 4,096 ms
(k/fs/bootlog.rs:32, 138), as one whole snapshot. In a group it would miss up to about 9.1 s plus the commit. The proposal
("Durable when it writes a line marked as a fault") does not fit: the writer sees a snapshot, not lines, and a hang prints no
fault line. **Make the log's flush a durable door.** It costs about one commit in 4.1 s and carries everyone's group with it, so the 5 s
timer then rarely fires; about 650 commits in rung 11 instead of 530, against 22,280. Nothing is lost against today. The last 4.1 s are
the log's own period, not this design's matter.

**(iii) "The cache and the clean-mount checks assume nothing is staged."** Yes, and two of them do harm, not only cost: F4 and F5. The whole list is §5.

## 3. Findings, ranked

### F1. The undo: §4 recommends a road that does not exist, and the savepoint list is incomplete. RUN
* Every verb can fail late (above). §4's reason, "`UNAFSPERMIT` already asks for room before anything is changed", is not so: `nospace_room` runs
  the call first and looks at room only after it answered NoSpace (crate/fs.rs:3688-3694).
* A fault can also wait: P03, one bad read of one refcount leaf. The unlink that met it answered **Ok**, 20 earlier files were still
  seen, then the group's commit refused (crate/fs.rs:2637) and **0 of 20 files were left**. A savepoint does not catch that, as the call did not fail.
* "Refcount map, held blocks, version ring, free count" misses: the length of the inode map (new ids), `imap_tree.dirty`, `rocompat`, `last` and `rounded`
  (the clock mark), the refmap's fault, `hint` and `busy`, `txn_versions_*`, `written` (the identity that settles a doubtful commit), `fresh_nodes`, the
  chunk cursor. In the kernel: the open-object states (F11).
* Old values are not enough. RUN P09: 39 of 40 blocks written by one call were freed and given out again by the next call of the same
  group; P09b: past the held cap 1,029 blocks of the call before were overwritten **on the disk** inside the group. After that no undo can bring them back.
* Missing rule: *a block freed since the savepoint is not given out until the call has succeeded; a call that met a map fault fails.*

### F2. The kernel drops the whole mount in many places; each now loses a group nobody is told of. RUN / MODEL / READ
* **Busy reads.** After any call that met a busy disk and landed nothing, k/fs/unafs.rs:1017 marks the mount stale if `!clean`, and `clean` is
  `ram_clean()`, false whenever a group is open. The next call reloads (967). The busy caller runs again and gets its answer. Nobody hears of the loss.
  The comment at 978 says why it was safe: "a busy READ left nothing in RAM". P02d.
* **Refusals and failed calls** ask for a discard: `batch_write` for ANY `Err`, also "exists" or "no-such-folder" (7581-7592); every failed root write,
  replace or rename-over, "no space" included (`publish_free`, 4281); a failed shrink (vfs.rs:2117); `set_attrs` (2593); rename over an open file (6024);
  an ACL row (unafs.rs:1387); a version restore (4395, 8005). A savepoint in the crate cures none of these.
* **Busy at the commit's second hold**: `STALE_ASK` (4757) discards what was staged. `Lost` (4781) runs "the op" again; a group has no op to run again.
* **Remounts**: log out lets go of the volume with `force_remount` (sysdisk.rs:112); a USB stick that re-enumerates as the SAME medium does too
  (mountcache.rs:379, verdict "same" follows). Neither commits first. A task that dies in the hold takes the mount with it (unafs.rs:3305, 4589).
* The design names `has_staged` / `ram_clean` users as work; it never names the discards. It contradicts §1 "nothing that a program … was told is saved" and "at
  most the last 5 seconds": this is a loss without a cut, and the programs run on.
* Missing rule: *with a group open there is no discard: one call is undone, or the group is declared failed (F3).*

### F3. A failed group does not close the volume. RUN
* §5.3: "the tree already has the state machine … a failed group goes that way". It does not. `writeheal::after` pauses only when the crate's standing left
  `Settled`; a commit that did not land and reloaded well stays `Settled`. RUN: after a double flush error, no memory, no room and a map fault the next call
  was taken and landed. That is the hole of §1(a). A single refused write counts one of six (`FAIL_MAX`) before anything closes.
* Of twenty programs that were answered, those that still hold the file open and then call `fsync` or close hear EIO. The measured build calls fsync four
  times. rename, mkdir, unlink and set-times have no open file; most writers have exited 0. So "an error at the group's commit reaches someone" rests
  on the message to the person alone; a machine with no screen has none. The design counts on a "`close`-time flush", and does not say whether a plain `close` then commits, waits or only reports.
* §5.5 "never tried again silently": the kernel does exactly that. A failed write phase is followed by a whole `commit` (unafs.rs:4740), P02g: one flush error,
  then Ok, no word. For HELD blocks that is honest, as they are written again. Blocks past the cap (F10) went to the disk earlier and are not, and
  only a disk RESET is counted as a loss.
* Missing rule: *any group that does not land latches read-only, whatever the cause, and "failed" is sticky for programs that open the volume later.*

### F4. Native reads of a staged file return other data, as success. RUN + READ
* `splitread` (unafs.rs:3555-3576) takes the extents from the in-memory inode, reads the blocks **from the disk** with the lock released, and accepts
  them if the root generation did not move. In a group the staged blocks are only in memory and the generation stands still. RUN P04, a new 24-block
  file: check passed, **0 blocks right, 19 of a deleted file, the rest zero**. The crate's own read was right.
* Who reads so: `NativeBackend::read` (vfs.rs:2235), that is every path read of the kernel and its apps. Linux programs read by descriptor through
  the crate (vfs.rs:5861) and are right. So a native app sees garbage, and one person's deleted bytes reach another's reader.
* It also breaks saving: `put_file_atomic` reads the temp back by that road (vfs.rs:4766, `read_back`) and would answer "read-back" for a good save.
* §7 says "readers … look in the held blocks first. That holds". Not for this reader.
* Missing rule: *a split read is taken only when the file has nothing staged.*

### F5. Every `open` of a native file is refused while a group is open. READ, sure
* `native_obj_open` answers `staged` if anything at all is staged (vfs.rs:5836). `open_obj` yields up to 5,000 times and then answers `io`
  (openobj.rs:260-266). A build is never without a group: opens spin until the timer fires, or fail with EIO.
* The reason given there is a promise: "a bound id always names a committed inode". It cannot just be deleted. RUN P07: a file made in a group that failed
  had id 5; the next file made, by another person, got **id 5**, and a read by the first descriptor returned the other person's bytes. The access list
  was asked at open only. The crate says elsewhere that ids are never reused.
* Missing rule: *an id given out is never given again in this boot, landed or not; descriptors of a lost group go `Gone`.*

### F6. The commit needs memory just when memory is low, and loses the group if refused. RUN
* The stage copies the whole held set (crate/fs.rs:2646-2655). P10: 7.4 MiB held, 7.4 MiB more at the stage. A 32 MiB group needs about 64 MiB. "Charged by the block,
  when they are staged" charges half.
* If one 4 KiB request is refused, the stage fails and **unwinds the group** (P02f). Some requests there cannot be refused at all (`alloc::vec!`, 2730): as far as I read, that is an allocation failure in the kernel and not an answer.
* So "low memory asks for a commit" (§6) is the likeliest moment to lose the group.
* Missing rule: *the commit's own memory is set aside before a call is answered, and a stage that finds none leaves the group as it was.*

### F7. Room: calls that succeed today fail in a group, and room promised is not kept. RUN
* Blocks freed by a call come back only at the flip. P06c, a volume 300 blocks from full: delete a big file, write one as big. A commit per call: both Ok. One group:
  the write answers "no space", and its failure **brings the deleted file back** (and removes a third file). `cargo clean && cargo build` on a small disk is this.
* P06b: 60 groups that spend the metadata reserve: in 1 all calls were Ok and the commit then had no block for its own maps. The group was lost. Rare, but nothing reserves it.
* P08: a person allows old versions to go to make room for a save. With a commit per call it lands; in a group it answers NoSpace (`own` is false with anything
  staged, crate/fs.rs:3686). §2's `Durable` commits after the call, so it does not help.
* Missing rule: *NoSpace commits the group and runs the call once more; the maps' blocks are counted when a call is staged.*

### F8. Two volumes: both copies of a file can be lost. PAPER + READ
* A FAT write goes out at once; a UnaFS write waits. `mv` of a Linux program from a stick to the home folder: copy (staged, Ok), unlink on the stick (on
  the disk at once), cut: **neither**. The design's row covers "a verb that copies and then deletes", that is native code; a Linux `mv` calls no fsync. Today this is safe.
* The same order breaks cargo with source and target on different volumes: source edited on UnaFS (lost), output on the other volume (kept, newer): "fresh" for good.
* `fsync` of a file on FAT asks that disk only (lnx/sys.rs:1066-1078).
* Missing rule: *a change that takes a name or bytes away on another volume lands the UnaFS group first.*

### F9. Durable doors that are missing. READ
* **`swap_in` / `StreamOut::finish`** (vfs.rs:4778, 6430): the streamed save. Its own comment names an export, a shot's mask and `cp -f`, and calls `cp -f` "a person's save".
  It ends in `rename_over`, not in one of the three functions the table lists. An app says "Exported" up to 5 s early.
* **The native path-write call** (pathauth.rs:125-190) is create or truncate, then writes: any native app that saves through it is not durable. The design says so and asks
  for a `sync`; until that exists these apps lose the "saved" they have today. Its truncate-then-write also has a window in which a group lands
  the EMPTY file. Today that state stands only for the time between two calls; in a group it can stand on the disk until the next commit, 5 s later. The same for a Linux program that opens with O_TRUNC and writes.
* Moves to and from the Trash, emptying it, attributes set by a person are not in the table: a reader must guess "wait".
* `replace_root` answers Ok for `Staged` (unafs.rs:4247): right today, a false "saved" the day the door forgets its mark.
* `fsync` today commits nothing (lnx/sys.rs:1066; vm.rs:1198 returns 0 for a native file). `O_SYNC` / `O_DSYNC`: `do_open` keeps only NONBLOCK and APPEND (sys.rs:358), so the flag is **dropped today**; §2 left that "to check".
* Eject, snapshot, key change, grow, remount read-only and suspend: snapshot, grow and `restore_version` commit by themselves whatever is staged (good, but a refusal unwinds, F1). Suspend and a volume nearly
  full are not named anywhere in the design.

### F10. The thresholds cannot do what they say. RUN
* "32 MiB of held blocks" is never reached: the crate holds at most `FRESH_HOLD_MAX` = 2,048 blocks = 8 MiB; the rest goes to the disk one block at a time, inside
  the call, under the lock. P05b: 37 MiB of files in one group, never more than 2,047 held, trigger silent.
* "One write larger than the threshold already lands in chunks" is so only with NOTHING staged (crate/fs.rs:3638), that is almost never in a group. P05a: a 27 MiB write
  in a group: not chunked, 4,871 single-block writes inside the call.
* Raising the cap to 8,192: the held set is a list searched from the front. P11: a lookup went from 10 to 21 us with 2,047 held (RUN); four times the list costs about four times the extra (PAPER).
* Reasons: 5 s has one (commits saved), but 10 s and 3 s would argue the same way. 32 MiB has none, nor has 1/64 of memory: 512 MiB of memory gives 8 MiB, less than one of the build's bigger files, so there the threshold and not the timer sets the pace.
* Two readings each: is "held blocks" data, or data, inodes, B-tree and map blocks? Is the timer from the first change of the group or the first after the last LANDED commit (a failed or busy commit)? If the commit takes 6 s, does the next start at once?

### F11. Waiting: the present bounds are 1.5 s, not 30 s, and readers do wait. READ
* Every use of the volume, **reads too**, waits for the commit ticket (unafs.rs:1053) for at most `TICKET_BOUND_MS` = 1,500 ms (4518), then answers Busy; a caller with interrupts off
  gets Busy at once. Linux calls ask again for 30 s; native apps, prefs and the desktop mostly do not. A 32 MiB group takes 1 s at the design's own 32 MB/s and over 3 s on a 10 MB/s stick: native reads and
  saves then fail. §7's "readers do not" wait and §6's "30 s" describe code that is not there.
* **Whole commits run under the lock with interrupts off, a block at a time** (crate/fs.rs:2646): on an encrypted root ALWAYS (unafs.rs:4700), on a restage (4744), after a failed write phase (4740), and
  whenever a plain `with_unafs` caller commits (ACL rows, version restore, name index, key slot). At the 0.8 ms a block noted in the crate, 2,048 blocks are 1.6 s and 8,192 are 6.5 s of a dead core. Today these are a few blocks.
* A 30 s bound that ends in an EIO "class" answer makes a slow stick fail builds whose data was fine.
* Open-object states are changed inside the call (`native_mark_orphan`, `State::Gone`) and are not undone with a group: a name that comes back can carry `Orphan`, and writes to it then skip the access check (openobj.rs `write_obj`, `st != Orphan`). Seen in code, not run.
* One writer can hold the rest: whoever writes fastest fills the stage and all wait for its commit. No fairness is stated.

### F12. fsync: what is unsaid. PAPER
* It commits the whole group: right (the folder entry and the rename before it go along, and a folder's fsync is the same). Say so, and say that its cost is everybody's data.
* "Wakes the task and waits" for WHAT? Two programmers: (1) until the running commit ends; (2) until a commit that holds my change lands. (1) is wrong if the running stage was taken before my last write. Rule: *wait for a landed generation at or past the change's own number.* Two
  fsyncs at once then share one commit.
* If the group fails, both callers must get EIO at once, and not from a second try.

## 4. The fixed points

| Fixed point | Holds? |
|---|---|
| one whole past state | the flip: yes (P01). The system around it: **no** (F1, F2, F3) |
| fsync, saves, unmount, eject, shut down, installer durable at return | listed doors: yes if built. Missing: `swap_in` and streamed saves, O_SYNC, log out before `force_remount` (F9, F2) |
| save by rename never empty or old under the new name | yes for `write` (P01, P02 controls); no for a mapping written home late (§1c); truncate-and-write is not a rename |
| an error at the commit reaches someone | **no**: P02d reaches nobody; else a message to a person only (F3) |
| staged data charged and bounded | **no**: the stage doubles it, the trigger never fires (F6, F10) |

Program A writes, B reads it and acts, cut: B's effect without A's cause cannot be on ONE volume, but for F1 to F3. Across volumes it can (F8).

## 5. What the present code assumes because every call ends in a commit

| Where | Assumes | In a group |
|---|---|---|
| unafs.rs:978, 1017 | memory not clean = a failed call's rest | drops the group (F2) |
| the `request_mount_discard` callers (F2) | only my own call is staged | drops the group |
| unafs.rs:4757, 4781 | a stage is one op that can run again | loses the group |
| unafs.rs:3576 splitread | same generation = same bytes on the disk | wrong bytes (F4) |
| vfs.rs:5836 | staged = a moment | opens refused (F5) |
| crate/fs.rs:3036, 3057 `txn_guard` | staged before the call = nothing | unwinds others' calls |
| crate/fs.rs:3638, 3686 | chunks and permits only with nothing staged | both off (F7, F10) |
| crate/fs.rs:4749, 5828, 6274 | the whole transaction is mine | a refusal undoes the group |
| unafs.rs:7149-7175 row and seal caches (`cache_use`: nothing staged) | staged = rare | the cache of owners is off: every rights walk goes to the disk |
| lnx/pages.rs:79 `root()`, names.rs | staged = rare | the name cache is not emptied, it is **off** for the whole group; `stat` gets dearer. With the flag removed and no more, it would answer STALE names: the generation is its key |
| lnx/pages.rs `look` | as the design says | keeps no page |
| unafs.rs:8187 `prove` | clean mount soon | "Saving works again" can stay unsaid |
| unafs.rs:978 `durable` | no flip = the call left nothing, may run again | a call that staged and then met Busy runs twice |
| crate `Drop` | everything is committed | a dropped mount loses the group silently |
| crate/fs.rs comment 2646 on | a whole commit is a few blocks | seconds with interrupts off (F11) |

§11's order puts the name cache by folder first. As the caches switch off in a group, that is right; but it needs the change number to be its key in the same step.

## 6. Tried and could not break

* The flip: 3,052 cuts, reordering before the barrier included. The refcounts and the free count stay right (fsck clean each time; also on the open group).
* Reads through the crate inside a group: contents, listing, stat and attributes were the same before the commit and after the mount.
* Times: no surviving file is later than the volume's mark after any cut, so a volume cut in a group does not run ahead. After an unwind the mark stays up (crate/fs.rs `adopt`), which keeps later edits newer. The
  no-room cap counts seconds and does not care about commits.
* Cargo on one volume with no undone group: a stamp never survived without the output written before it.
* Rewriting one file 100 times in a group with little room: Ok (P06a); blocks made and freed in the group are used again.
* fsync of one file: its folder entry and earlier renames always come along.

## 7. Not read, not tested

Not read, by my limits: k/drivers (which disks answer busy, how often), k/syscall.rs (ACL persist sites), k/power, k/video, unaapp.rs, the shell's `mv`: which app saves by which call is therefore open; it would need those files.
Not tested: a kernel, a real disk, two cores. P02d and P02e copy the kernel's rule into the probe. How often Busy is met in a build is not known to me; one is enough. The crate was built without `std`, versions on in half of P01.
The probe ran in a scratch workspace that points at the tree's crate, with the tree's lock file, offline, sealed.
