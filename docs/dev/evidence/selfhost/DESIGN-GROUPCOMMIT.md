# DESIGN: one commit for many changes (UnaFS)

State: a design for review, 2026-12-30. No code. Read from the tree at 76c1a78c3; "by reading" where nothing was run.
Ledger: SR10885 names the cost; the work gets its own id from the seat.

## 0. What is true today

- Every changing call is one commit. `with_unafs_write` (crates/kernel/src/fs/unafs.rs) runs the call with the crate's
  autocommit off, stages, writes the stage with the volume's lock released, and flips one root sector. Each commit has two
  barriers: after the blocks, after the root.
- There is no timer and no threshold. `fsync` on UnaFS only writes mapped pages home (linuxabi/vm.rs `fsync`): there is
  nothing else to do, since every write was durable when it returned.
- Rung 11 (kernel image, 2,657 s): the root generation went from 16,518 to at least 38,798, so 22,280 commits or more. The
  same build on Linux asks for four fsyncs (the cloud seat's count).
- Of 801 s in calls that did not wait for another program, `write`, `open`, `mkdir`, `unlink` and `unlinkat` took 535 s. That is
  the most grouping could touch; the part that is really commits is not measured yet (`open` is split from `open+O_CREAT` since
  026baae60, not yet run on a rung).
- The name cache (linuxabi/names.rs) is emptied by every commit. `stat` 63 s and `readlink` 40 s are paid mostly for that (§9).

## 1. The promise

After a power cut the volume is the state at SOME past commit, whole, never a mix. That does not change: the root flip
stays the single point of change. What changes is how old that commit may be.

**N = 5 seconds**, counted from the first change of a group. **Threshold: 32 MiB** of held blocks, or 1/64 of memory if that is
less. Whichever comes first commits.

What a person can lose: at most the last 5 seconds of changes that no program asked to make durable, plus the time the
commit itself takes. Nothing that a program or an app was told is saved.

2 s was weighed: it loses less, and costs 2.5 times the commits in a steady build. At 5 s rung 11 would make about 530 timed
commits against 22,280. If the review wants 2 s the design is the same.

## 2. What is still durable when the call returns

The rule for code: **a changing call may wait, unless its caller says `Durable`**. The doors that say it:

| Door | Why |
|---|---|
| `fsync`, `fdatasync` (linuxabi/sys.rs 74, 75) | the program asked. Mapped pages first, then the group |
| `sync`, `syncfs` (`sync_all`) | the same, for the volume |
| writes to a file opened `O_SYNC` or `O_DSYNC` | the same. To check when built: whether the open keeps the flag today |
| `msync(MS_SYNC)` | the same |
| `MountTable::save_file`, `put_file_atomic`, `put_store_atomic` | the native "save and make durable" (below) |
| eject, unmount, restart, shut down | `power::prelude` and `flush_owed` flush only FAT's owed entry today: they must commit the group first |
| low battery | it goes through the shut-down verb by reading (`video/powerui.rs lowbat_service`); a test must show it |
| the installer and its image writer, removal of the system | the next step may be a restart |
| log out | the person may pull the plug next |
| a device's ACL and ownership rows (`rootacl.rs`, `users.rs`, `native_acl_write_r`) | a right taken away must not come back |

**The native save.** The app-facing answer "saved" comes from `save_file`, `put_file_atomic` or `put_store_atomic`, whatever the app. All
three commit the group before they answer Ok. An app that uses `create` + `write` by hand does not get that promise; it needs a
`sync` call in the native interface. There is none today that I found. It is an ABI addition, and the ABI is closed to me: a need.

### Every native writer

From a grep of the callers of the changing calls, tests left out. "Now" = durable before it answers. "Wait" = joins the group.

| Writer | Class | Reason |
|---|---|---|
| video/textedit.rs, quarry/ops.rs, columns.rs saves | now | a person's document |
| prefs.rs, video/settings.rs | now | a setting is set when the switch has moved; rare |
| drivers/ehci/bthid.rs (Bluetooth bonds) | now | a lost bond locks the keyboard out |
| fs/users.rs (accounts, home folders, owners) | now | sign-in depends on it |
| fs/pathauth.rs, fs/rootacl.rs, fs/apptrust.rs, `native_acl_*` | now | rights |
| unaapp.rs (install an app) | now, one group at its end | many files, one answer |
| install/abimage.rs, install/uninstall.rs, fs/bootdisk.rs, fs/rootdisk.rs, fs/bootfat.rs | now | the next step may be a boot |
| video/panicscreen.rs, bootwit.rs | now | written because the machine is failing |
| selfdiag.rs, `bootlog` last flush | now at power off, wait otherwise | the log's use is after a crash; see below |
| video/prtscr.rs, shotmask.rs | wait for the pieces, now at the end | a picture is whole or not there |
| shell.rs verbs (`mkdir`, `cp`, `mv`, `rm`, `touch`) | wait | as on Linux |
| quarry dragdrop.rs, folderview.rs, live.rs (move, new folder, rename) | wait | the window shows it; at most 5 s |
| a verb that copies to another disk and then deletes the source (the desktop only copies there, dragdrop.rs:15; the shell's `mv` to be read) | now, before the delete | else both copies can be lost |
| fs/assoc.rs, filetype.rs, sysleaf.rs, attrsys.rs, attrfacts.rs, appres.rs | wait | the system makes them again at boot |
| fs/nameindex.rs, geodew.rs | wait | an index, rebuilt |
| fs/heldhome.rs | now | moves a person's home |
| window2.rs, sonde.rs | to read before code | I have not read what they write |
| Linux programs: create, write, truncate, rename, unlink, mkdir, set times | wait | the point of this |
| versions kept by `replace_contents`, versions handed over by a rename | as the call that makes them | same transaction |

**The boot log is the one real loss for us.** A log that waits 5 s misses the last 5 s before a hang, which is what it is read for.
Proposal: its lines wait like the rest, and its owner asks for `Durable` when it writes a line marked as a fault. The review should
judge this row first.

## 3. Order

- Changes are made to the one in-memory tree in the order the calls ran, and a commit writes that tree. A later change can
  therefore never be on the disk without an earlier one. No list of operations is replayed.
- Save by rename (`write tmp`, `rename tmp over file`): the new name can surface only with a tree in which the write of `tmp` was
  also made. So the new name always has its new contents. The old name with the old contents is the other possible state.
  Linux with ext4 needs a special rule here; copy-on-write with one root does not.
- One hole to close: a write that failed in the middle. Today the write answers an error and its own commit is undone. In a group
  the rename may follow and be committed with a short `tmp`. That is what Linux does too, and the program was told. Unchanged.
- **Mapped pages** are not in the group until they are written home. As now, and as on Linux without `msync`.

## 4. A call that fails must be undone alone

This is the hard part, and there is no code for it today. `txn_unwind` drops everything staged. With one call per commit that is
right. In a group it would undo calls that were answered Ok.

- **Proposal:** a savepoint per call. The crate already keeps the first old value of every inode-map entry it changes
  (`imap_undo`). The same is needed for the refcount map, the held blocks, the version ring and the free count: a list of old
  values since the call began, dropped when the call succeeds, played back when it fails.
- **Alternative:** before a call that may fail late, commit what is staged. It is simple and right, and costs a commit for each
  such call. Which calls can fail late is to be listed (`UNAFSPERMIT` already asks for room before anything is changed).
- Recommendation: build the alternative first, count how often it fires in rung 11, and build the savepoint only if it is many.

## 5. A disk error at the group's commit

The calls have been answered. The error must still reach someone:

1. Every open file changed since the last commit that landed is marked. The next `fsync`, `msync` or `close`-time flush on it answers
   EIO, **once per open file**. After that a new `fsync` with nothing new answers Ok, as on Linux.
2. `sync` stays without an answer (it has none); `syncfs` answers EIO once per open file.
3. The volume: the tree already has the state machine (`writeheal`, fs/unafs.rs: `writes paused`, then `read_only`, with a message to
   the person). A failed group goes that way. Reads go on from the last saved state.
4. **What must be new:** the staged changes are gone from memory after that, though programs were told Ok. The message must say so:
   "The last changes could not be saved" with the number of files. Today no message can need to say that.
5. A failed group is never tried again silently and then reported as good (the cloud seat's rule of note 100: a flush tried again
   after a drive reset answers Err).

**Recommendation:** read-only after a failed group, not paused. A paused volume that comes back has forgotten files that programs
believe are there; a build that goes on over that is worse than one that stops.

## 6. Memory

- Held blocks are kernel memory and are charged as such, by the block, when they are staged.
- At the threshold (§1) the call that crosses it commits the group itself, or waits asleep for the commit that is running.
  Never a refusal, and never an unbounded wait: the wait has `diskwait`'s bound (30 s), then EIO-class answers as today.
- Low memory: the memory builder's reclaim must be able to ask for a commit. A touch point (§8).
- One write larger than the threshold already lands in chunks (HELDCAP). The chunks stay; each is then a group.

## 7. Readers, and the wait of others

- Readers go through the same mount object and look in the held blocks first (`read_held`). That holds between calls as well as
  inside one, by reading; it has never been used that way, so it needs a probe.
- `ram_clean()` and the "committed view" of a closed mount assume that nothing is staged between calls. Every user of
  `has_staged()` and `ram_clean()` must be read again. This list is the first work item.
- Kernel page cache: keyed on the inode's change number (`change_of`), whose second answer is "something is staged". With a group that is
  nearly always true, and the cache would stop keeping pages. The number itself must move at each change, and the flag go.
- **While a group is written**, new changes today make the flip answer `Restage` and commit everything again under the lock. Step 1:
  writers wait asleep for the running commit, readers do not. Step 2, if the wait shows: a second group collects while the
  first is written. That needs two stages in the crate and is not proposed for the first round.
- **Who commits:** a kernel task of its own, so no program's slice carries a commit; `fsync` wakes it and waits. The task must yield
  between commands, and the volume's lock must not be held across one. The reads made under the lock (603 of 4 KiB in a
  64 MB write, 0.9 ms each) remain, and the driver's wait spins: the storage builder's need. Without it the core of the commit task is still
  held up to 8 ms at a time.

## 8. Touch points in files of others (not edited by me)

- **File times:** the highest-time mark and the clock floor are written with a commit. A stamp given to a file in a group that is lost must
  not leave the clock ahead: the mark must be part of the same tree. The no-room cap counts seconds, not commits: to check by that
  builder.
- **Storage:** its flush bound of 30 s. A group's two barriers must each be under it, so a 32 MiB group must be written and flushed in less.
  At the 32 MB/s seen in `writeyield` that is 1 s; on a slow USB stick it may not be. On sticks the threshold should be smaller.
- **Memory:** §6, the charge and the ask for a commit.
- **Reap:** a task killed while it owns the commit ticket. With a commit task the ticket is no longer a program's: this gets simpler.

## 9. A step of its own: the name cache by folder

Independent of all the above, and it can come first.

- Now: one number for the whole volume. Any change anywhere forgets every name.
- Proposed: an answer about `/a/b/c` is kept with the change numbers of `/`, `/a`, `/a/b` and of `c`, and is good while they stand. The crate
  has these numbers (`change_of`). "Not there" depends on the folder's number, which moves when a name is made in it. An
  access list is on the folder or the file, so its change moves the number too: to be checked for every ACL row, or a right taken away
  could be answered from memory. That check is the condition for building this.
- What it can save: at most the 103 s of `stat` and `readlink` in rung 11, plus the lookup part of `open`. How much of the 5 ms per `stat` is
  disk and how much is the walk of rights is not measured; the cost table now prints disk commands per call.

## 10. Probes, red first

Each is written and seen to fail against a wrong build (named) before the code is trusted.

1. **Cut at every write of a group** of mixed calls: the volume mounts as one of the past commits, whole; `fsck` clean. The unafs suite
   has the harness (tests/common/replace_harness.rs, tests/commit_split.rs). Red: flip before the blocks.
2. **Save by rename** cut at every write: the name has the old contents or the new, never none and never short. Red: two groups with
   the rename in the first.
3. **A call fails in the middle of a group** (no room, a read error): the earlier calls stand, the failing one left nothing. Red: today's
   `txn_unwind`.
4. **fsync after a failed group:** EIO once per open file, two files, two programs. Red: Ok.
5. **Durable doors:** for each row "now" in §2, cut the power right after it answers: the change is there. Red: the door without its mark.
6. **Low battery, restart, shut down, eject, log out** with a group open: nothing is lost.
7. **Memory bound:** write 1 GiB without fsync; held memory never passes the threshold by more than one call; no refusal.
8. **Timer:** one change, then idle: on the disk within N + the commit's time. Red: no timer.
9. **Read after write** through another descriptor, a listing, `stat`, a mapping and a native app, before the commit.
10. **64 MB write with a second task on the core:** absent under 50 ms (`tests writeyield`, unchanged bound).
11. **Rung 11 again:** same bytes, with the commits counted.

## 11. Order of work, each step reviewed

1. Name cache by folder (§9). 2. List the users of `has_staged` / `ram_clean`; make the change number move by itself. 3. The `Durable` mark on
the doors, with grouping off: nothing changes, probes 5 and 6 pass. 4. Grouping with N and the threshold, commit before a call that
may fail late, the commit task, errors (§5). 5. Savepoints, only if step 4's count asks for them.

## 12. Not known

- How many commits rung 11 made in all, and what one costs there on average.
- The depth of late failures (§4), and what `window2.rs` and `sonde.rs` write.
- Whether every medium's flush tells the truth (a USB stick answers `IssueOrderOnly`: there the promise of §1 does not hold today either).
- aarch64: the crate is shared; the kernel side there commits whole under the lock. This design is for x86_64 first; there the grouping
  would stay off.
