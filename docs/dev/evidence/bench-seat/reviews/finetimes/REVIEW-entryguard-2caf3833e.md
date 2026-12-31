# Review: join-0d-entryguard.patch at 2caf3833e, against stage 4595a749f

READ = read in the source at 4595a749f with the patch applied. RAN = run by me on the host.
Not run: the kernel itself, QEMU, any type check of the kernel, any metal. The kernel road is READ only; my probes copy its order of calls.
Scratch: `/home/pmes/src/github.com/pmes/exec/scratch/reviews/finetimes/guard/` (`review_guard.rs`, `review_guard.out`, `layout.out`, `images.out`).
Line numbers are of the patched tree. K = `unaos/crates/kernel/src`, C = `unaos/libs/fs/unafs/src`.

## Answer 1: can it refuse a save on a sound volume? None found.

The short reason (READ): on versions 6 and 7 the guard refuses only where the crate's own check already calls the volume bad.
`parent_link_faults` (C/fsck.rs:377-404) asks the same parent and name of every entry, more strictly (it also faults parent 0), and
`is_clean` (fsck.rs:94) includes it. The one extra question is number >= 5, and the crate never gives 1 to 4 to an entry.
The installer runs that check on the copy (K/install/unafsmirror.rs:241) and again after the grow (:251).

| shape | finding |
|---|---|
| create, mkdir, batch, replace_fresh | READ: parent and name go into the inode's first write, same transaction as the entry (fs.rs:4437, 4582, 4666, 4120) |
| rename, rename_over, move to the orphans | READ: `rename_once` writes both (fs.rs:5157), same transaction; one body for all three |
| relink, fsck repair | READ: write the entry's own place (fs.rs:6993; caller K/fs/heldhome.rs:510 passes the entry's folder and name) |
| replace_data, write, truncate, attributes, times, restore_version | READ: read the inode, change it, write it back; parent and name kept |
| snapshot | READ: no call puts a snapshot back as the live tree; the live map leads to live inodes |
| versions 3 to 5 | READ: no trailer written, parent reads 0, only the number is asked |
| 3-5 to 6/7 | READ: only by copy into a fresh volume (legacy.rs:267), which stamps all. 6 to 7 rewrites the maps, not the inodes |
| "older object on a later volume" | READ: no code at this tip makes one; harmless if one exists (parent 0) |
| did an early version 6 forget the rename? | READ (git log -S): the rename stamp arrived in 18ec8985e, the commit that made version 6 |
| names over 255 bytes | READ and RAN: stored as "no name", the guard then asks the folder only; 254/255/256 and multi-byte names tried |
| case, normalisation | READ: entries are compared byte for byte (fs.rs:4649); lower case is used only in the name index. RAN: `File`/`file`, decomposed é |
| host image tool | READ: init, put, filetypes, attr-set, all through mkdir / create_file / create_files_batch (tools/unafs/src/main.rs:757-840). No raw writes |
| installer | READ: a sector copy of the volume (unafsmirror.rs:111) or a fresh `UnaFS::format`; inode numbers, parents and names are carried as they are |
| hard links | READ: none. Entries are pushed in four places (add_entry, batch, replace_fresh, rename). Linux 86 and 265 are not in the call table, so linkat with any flag is not served. No link verb in the crate, its tests or the tool |
| symlink kind | READ: no crate verb makes one |

RAN:
- `sound_fuzz`: versions 3 to 7, 12 seeds each, 160 steps, all naming verbs above plus snapshots, versions, attributes and remounts. Every
  entry was asked after every step: 148,629 questions, 0 refused. 60 of these volumes were then copied to the newest form: 0 refused.
- `spilled_inode`: 400 extents with versions, moved: 0 refused.
- `images`: 8 real system images on this machine, opened read-only, several of them written by a booted kernel (root generations 5 to 2281):
  44,074 files plus their folders, 0 refused, 0 with parent 0. NOT covered: the images whose volume is keyed (road-ssd-*, road-stick,
  two twoboot-sys) could not be opened without a password. So no installed internal disk was swept. READ: the key sits below the crate, block by block.

No new way to fail on a read either (READ): `rename_over` now reads the moved inode even when nothing is replaced, but
`native_write_or_say` has read that same inode just before, for the kernel too.

## Answer 2: the cost

### 2a. Measured: what one flipped bit does (RAN `every_bit`)
A small version 7 volume, three saves in a row over one file, three targets, each bit once. This model has no access rows (see 2b).

| flipped | bits | today | A | B | C |
|---|---|---|---|---|---|
| entry's number | 192 | 10 lose another file | 0 lost | 2 lost (same folder) | 10 lost |
| own parent | 192 | all save, and the save heals it | 192 never save again | 192 never save | all save |
| own name | 200 | 175 save and heal, 25 unreadable already | 175 never save | 175 save | 175 save |
| own name length | 48 | 24 save and heal, 24 unreadable already | 24 never save | 24 save | 24 save |

Today a save over a file with a bad own name REPLACES the bad inode, so it heals the damage. The guard makes it permanent. With no
repair tool on that disk, that file never saves again. This is the second thing you said must not happen.

### 2b. In the kernel a bad own PARENT is mostly refused today already (READ)
`rename_over` calls `effective_row` for the replaced file (vfs.rs, after the guard). That walks up by parent number (K/fs/unafs.rs:7227, 7568);
a walk that ends nowhere is a doubt, and the save answers Denied. RAN on 6 real images (`real_layout`): 81 to 86 % of single flips of the
parent end that way. So for the parent the guard adds little on the save road. It adds the whole cost on the unlink road
(`USERS.DAT`, `HOLOCRON.DAT`, old logs), where the kernel principal is not asked for a row. The patch text does not say this.

### 2c. How much of the damage is caught, on real layouts (RAN `real_layout`)
Files under /settings, /system, /var, /home of 6 real images, every bit of the entry's number: 79 to 83 % lead nowhere (refused today),
about 11 to 15 % lead to a file of ANOTHER folder, 5 to 6 % to a file of the SAME folder, under 0.1 % to 1-4.
B stops the other-folder part and 1-4, which is 67 to 75 % of the harmful flips. A stops all. C stops almost none.

### 2d. What each refused save does (READ)

| file | on refusal | stops or loops? | words |
|---|---|---|---|
| `/var/log/boot.last` (bootwit.rs:161) | ignored | no. The number stands still: every boot is the same n, its `boot.<n>` witness and a panic log of that n are written over, old ones not rotated. The "set aside (boot n)" note shows a wrong n | none |
| `/var/log/boot.<n>`, `diag.<n>.md` | state "error" | no | serial only |
| `/var/log/boot-<n>.log` (fs/bootlog.rs:51) | a new file each boot; a refused rotation is ignored and tried next boot | no; one old log stays | one serial line |
| settings files (prefs.rs:655) | change rolled back, old file whole | no | card "Setting not saved: The disk refused it. This change may not last." True |
| settings change kept while the disk was busy (prefs.rs:3239) | asked again for the whole session, pace 1 s up to 8 s | retries without end, paced; each round writes and removes `.new` | "Settings can't be saved yet". "yet" is wrong here |
| machine copy of settings (prefs.rs:2171) | `wrote=0` | no; the sign-in screen keeps old looks | serial only |
| `/system/USERS.DAT` (users.rs:3832, sysleaf.rs:152) | publish stops at the unlink; the old accounts stay whole and `USERS.NEW` stays beside it | no. Sign-in only reads. Making an account or changing a password fails and is rolled back | "Storage error / changes were not saved". True |
| `/system/HOLOCRON.DAT` | same road | no | an I/O error to its caller |

- First session on a new volume: these files do not exist or were just made, so a refusal needs damage that is minutes old.
- Install: no step of it saves through the guard onto the target. But the same damage on the STICK already makes the install end as failed
  today ("NOT clean", selfinstall.rs:1579), guard or not. Not a regression.
- A leftover `<path>.new` with a bad entry or bad own name blocks every later save of `<path>`: `put_file` unlinks it first (vfs.rs `put_file_said`)
  and the unlink is refused. A cut between the write and the swap is what leaves one. The patch text does not name this case.
- Orphans: one refused entry leaves `ORPHANS_READY` false for the boot (pathauth.rs:690). Then the deletion of an OPEN file answers busy. Only
  the Linux layer pins files, and the kernel's own saves never delete a pinned one. It cannot block boot, sign-in or install. The stamp
  of the trees does not depend on it.

## Answer 3: does it do what it says, and what goes around it

For 1 to 4 and for a wrong parent on version 6/7: yes, on unlink and rename-over (READ; RAN on the host copy). It sits before
`native_begin_unlink`, so a refusal leaves no open file in the state "Unlinking". Nothing is staged before it.

Everything that uses the mount table's `unlink`, `rename_over`, `put_file`, `put_store_atomic`, `put_file_atomic`, `swap_in` is guarded.

| caller | guarded? |
|---|---|
| Linux unlink, rename over a file (linuxabi/sys.rs:897, 921) | guarded |
| Linux rename to a free name (sys.rs:921) | NOT (plain rename) |
| ring-3 unlink (pathauth.rs:125) | guarded; its rename: NOT when plain |
| boot counter, witness, diagnosis (bootwit.rs:161, 163, 180), boot log rotation (bootlog.rs:60), panic log (panicscreen.rs:379, 391, 468) | guarded |
| settings (prefs.rs:203, 655, 2171), Bluetooth bond (bthid.rs:2489) | guarded |
| accounts and Holocron (sysleaf.rs:117, 129) | unlink guarded; the closing rename (sysleaf.rs:160) NOT, its temp was made in the same call |
| a person's save, TextEdit and shell (vfs.rs `save_file` -> `replace_contents`, 2386) | NOT: writes in place through the entry, so a bad number overwrites the other file |
| orphans at last close (vfs.rs:6012) and at boot (pathauth.rs:690) | guarded |
| orphan whose last pin went during the move (vfs.rs:6004) | NOT, entry just written in the same hold; fine |
| held homes, set-aside logs (unafs.rs:7657, heldhome.rs:673, pathauth.rs:533) | NOT (plain rename) |
| remove folder (vfs.rs `remove_dir`) | NOT; the crate refuses root and non-empty, a number 2-4 is "not a folder" |
| access rows of FAT files (unafs.rs:1619, 1643) | NOT; direct crate unlink in the root. Called from aarch64 only |
| test legs: unafs.rs 2133-2987, 4921, 5020, 8529, 8657, 8858; nameindex.rs:172-180; unafsgrow.rs:52 | NOT; each removes a file it made |
| installer (install/*.rs) | no direct unlink or rename on UnaFS; uninstall.rs:95, 180, 191 guarded |

## Answer 4: lock and cost (READ)

- Check and act are in one `with_unafs_write` closure under one MOUNT hold; the crate re-reads the folder's list in that hold. Nothing
  can change the entry between. A closure that is run again asks again.
- Unlink: no extra inode read (already read). Rename-over of an existing file: none, the same two reads in another order. Rename-over
  onto a free name: one more inode read. Each orphan freed: one path walk and one inode read more.
- The write hold runs with interrupts masked (`attempt_span`, unafs.rs:6145). The extra read is of a block read a moment earlier in the same hold.
- The refusal prints one serial line inside that hold, limited to one per entry. Existing code there does the same.

## Answer 5: the probes

RAN the author's probe on 4595a749f plus the patch: 8 of 8 pass. With the guard off, on the same tree: 6 pass, 2 fail
(`another_files_number`, `the_numbers_2_3_4_are_refused`), as stated. The other six are sound-volume tests: they are red only if the guard
refuses too much, so the guard's absence cannot turn them red. That is right for them.
`every_inode_has_one_name` never calls the guard and would pass whatever the guard did.

Sound shapes with no probe of the author's: batch create and the host tool's image; replace_fresh; relink and fsck repair; a volume copied from
version 3-5; an inode with spilled extents or versions; attribute rewrite, truncate, restore_version; multi-byte names at the 255 edge;
the orphan road; grow; a keyed volume. My probes cover all but relink, the orphan road, grow and a keyed volume (`fsck` with repair was run on sound volumes only). No probe of the author's covers the COST (own parent or name flipped).

## Answer 6: recommendation

**B (number and parent only): it stops 67-75 % of the harmful flips on real layouts, and unlike A it does not turn a bad own name, which the next save heals today, into a file that never saves again.**

- A buys the same-folder part (5-6 % of number flips) at the price of every flip in every name (about 100 bits a file).
- C leaves the danger as it is, since 1-4 is under 0.1 % of flips.
- B is one condition less in `entry_own`: drop `&& ino.name...`. The patch text, the doc comment and two rows of the probe change with it.

Better than all three, for the round after: refuse only when the place the inode NAMES does lead to that inode (list `ino.parent`, look for
this number under `ino.name`). A stolen file still has its right entry; a file with a bad own name or parent has none there. RAN as rule D in
`every_bit`: 0 other files lost, 0 saves newly refused, on all 632 flips. It costs one folder listing, only on a mismatch. It has had no
other review and no kernel build.

## Findings

HIGH
- H1. As written (A), a flipped bit in a file's own NAME makes that file unsavable for good, where today the next save heals it (RAN, 199 of 248 name and length flips). No repair tool will run on that disk. B removes it.

MEDIUM
- M1. With A or B, a flipped own PARENT blocks `USERS.DAT` and `HOLOCRON.DAT` for good (unlink road, READ); accounts stay readable, sign-in works.
- M2. A leftover `<path>.new` that the guard refuses blocks every later save of `<path>` (READ); not named in the patch text.
- M3. A person's save in place (`replace_contents`) goes around the guard and overwrites the other file (READ). As today; the patch text says so only as "a write through the entry".

LOW
- L1. `boot.last` refused: the boot number stands still, silently (READ).
- L2. "Settings can't be saved yet" is a wrong sentence for a lasting refusal, retried every 8 s for the session (READ).
- L3. No installed, keyed volume was swept by the author or by me.

## SECOND LOOK: B at 282d0e964

**B may go into the first-boot tree: yes. No change is required first.** The kernel was not built or booted by me; the crate checks ran on the host.

### 1. The `.new2` road

It gives no caller a right it did not have (READ).
- The error that opens it, `"unafs-damaged"`, is made only by the UnaFS mount (`entry_guard`, `native_miss`). There `Actor::hand` never lends the
  kernel's authority: `desk_write` is `false` for every backend but FAT. So a person's `.new2` is made as that person, and the unasked third
  name does not matter. On FAT, where the authority is lent, the error does not arise.
- `.new2` goes through the same calls as `.new`: the machine-store wall, the right on the object, the right on its folder.

| `.new2` is already there and is | what happens (READ) |
|---|---|
| someone else's, caller a person | `Denied`; nothing removed; the clean-up `unlink` is denied too |
| someone else's, caller the kernel | removed and replaced, exactly as `.new` is today |
| a folder | `IsADirectory`; the clean-up answers the same and removes nothing |
| a link | cannot be: the crate has no links |
| the caller's own document of that name | replaced without a word, as `.new` is today; only while `.new` is damaged |
| damaged too | one retry only, then `"unafs-damaged"`; the save fails, `<path>` is untouched |
| a sound leftover of a cut | replaced by the next save that needs it (RAN, the author's probe) |

Rights are per folder and per object, not per name, so "may write `x` but not `x.new2`" arises only when `x.new2` exists and is another's.

Name length: no limit found in the crate's create road or in the VFS (READ). My random operations made and saved 255- and 256-byte names (RAN);
B's predicate does not ask names at all. A 254- or 255-byte name plus `.new2` was not run as such.

### 2. Does B refuse anything on a sound volume

No case found. RAN with B's own `entry_own`, cut out of the patched file:
- random operations, versions 3 to 7: 148,629 questions, 0 refused; 60 migrated volumes, 0 refused; 400-extent inode on v6 and v7, 0 refused;
- 9 real images, about 44,077 files (first written as 88,154, counted twice): 0 refused. Keyed volumes were not opened (no password), so an installed, keyed volume is still unswept;
- the author's probe: 10 of 10 with the patch; `off` 4 fail; `second` 1 fails. Same as the author's out file.

One bit flipped, B against today (RAN): own name and length, no difference (H1 is gone); entry number, other file lost 2 instead of 10 of 192;
own parent, 192 of 192 never save, where today all do. That last one is the known price of B (M1) and stands.

### 3. What else changed between the two patches

Only: the name dropped from `entry_own`, `put_temp` and its two callers, comments, the patch text and the size row (READ). The guard sits in the same places.
M1, M3 and the USERS.NEW leftover are now said in the text. M2 is cured for the swapped and the streamed saves, except as in L4.

### Findings (all LOW, none blocks)

- L4. `.new2` is not reached when the damaged `.new` leads to a folder (`IsADirectory`) or to an object the caller may not change (`Denied`, asked
  before the guard). Saves of that path stay blocked, as today (READ).
- L5. `.new2` is unknown to the code that looks for `.new`: `prefs.rs` 327, 452, 2043, 3672 and `install/uninstall.rs` 189. A cut can leave one
  behind for good. It does not become a settings domain (`valid_segment` refuses the dot) (READ).
- L6. If `<path>` is missing and the swap fails, the only copy is kept as `.new2`, and the settings reader adopts `.new` only (READ). Needs two faults.

### A rule I broke

The three runs of the author's probe started with 7 GB of memory available, under the 8 GB floor: my script printed the number and did not stop on it.
They finished normally. The later runs were behind a check that refuses under 8 GB, and started at 8.6 and 8.5 GB.

## THIRD LOOK: M at c4ff0ef0f

**CAN REFUSE A SOUND SAVE under M: none found.** Pick for the first boot: **M**. Best with one more condition (below), which can also follow later.
Tree: cad484287 plus the patch, in my scratch folder. The crate checks RAN on the host, with M's two questions cut out of the patched file.
The kernel was not built or booted by me; the road around the guard is READ, and copied into my probe.

### The other seat's table beside my 67 to 75 %

Both are right: theirs is one folder of 92 names, where a wrong number nearly always meets a sibling; mine counted number flips on installed-image layouts, where 66 to 75 % meet a file of another folder.
My reasoning, not a measurement: the small folders the system itself saves into (settings, accounts, log) are like mine; a person's folder of pictures or notes, filled in one go, is like theirs, and most personal files will live there.
Both mixes are single-bit models; a disk that loses whole sectors is neither.

### 1. Can M refuse a sound save

RAN, both questions, and beside them a check that no folder holds one number twice:
- random operations, versions 3 to 7: 148,629 entries asked, 0 refused; 60 migrated volumes, 0; a 400-extent inode on v6 and v7, 0;
- 9 real images, 44,078 files: 0 refused, and `entry_alone` never needed its scan. Keyed volumes were not opened;
- the author's probe, patch on: 13 of 13, the same counts as the author's.

(The second look's "88,154 files" was a slip of mine: one pattern counted twice. The figure is about 44,077.)

The scan (READ unless marked):
- **Lock.** It runs inside the closure of the act, under the same mount hold and commit ticket, on the committed tree, before anything is staged. No gap.
- **When.** Only where the inode does not say exactly the name. On the version 7 volume the installer makes, a sound file of a name up to 255 bytes never causes it.
- **Cost, RAN,** 10,000 names: 93 block reads. A delete there already costs 202 to 218. A save asks up to three times, so on versions 3 to 5 it adds about 280 reads.
- **Task.** It runs on the caller's task and counts against its time: 100 ms in all for the drawing task.
- **Failure.** `fs.ls(parent).ok()` turns a failed read, a timeout included, into `"unafs-damaged"`: a refusal, with the true reason lost. On a
  sound volume that needs a version 3 to 5 volume or a name over 255 bytes, AND a read that fails just after the same folder was read. It is not lasting.

### 2. H1 again, and siblings

My 248 own-name and length flips (RAN): 49 cannot be read with or without a guard. Of the 199 that save today, **182 save and heal under M, 17 are refused.**
All 17 are a stored length that grew, so the name reads as itself plus zero bytes. Own parent: 192 of 192 refused, as under A and B.

One bit apart in ASCII (RAN): 15 of the 45 digit pairs (01 02 04 08 13 15 19 23 26 37 45 46 57 67 89); every letter and its capital; 55 of the 325 letter pairs.
Of the neighbours 00-01 to 98-99, 50 of 99. So `log1` and `log3` are; `a` and `ab` pass as a beginning.

**Wrong sibling by a flipped NUMBER: `entry_alone` stops it.** **Wrong sibling by a flipped NAME: it does not.** `letter 00` becomes `letter 10` in the
list; now two entries have that name and two different numbers. The first one found is the wrong file, its stored name is one bit off, its number is alone: both
questions pass, and the save over `letter 10` destroys `letter 00`. RAN, every bit of a folder's list, a save over the name, version 7:

| 92 names `letter NN` | flips | no guard | number only | B | M | A | M + name alone |
|---|---|---|---|---|---|---|---|
| number flip: another file lost | 589 | 574 (+3 mount no more) | 571 | 532 | **0** | 0 | 0 |
| name flip, wrong entry found first: lost | 270 | 270 | 270 | 270 | **270** | 0 | 0 |
| name flip, wrong entry found second: lost | 270 | 270 | 270 | 270 | 270 | 270 | 270 |

19 mixed names (`IMG_0001.png`, `boot.1.log`, `a`, `ab`): number flips 84, lost 74 with no guard, 0 under M; name flips 5 and 5, all lost under M.
On version 5, M loses 39 of 589 and 15 of 84 number flips, and every name flip.

The author's "0 lost" is of number flips only, and the patch text says so; but its list of what is not caught does not say that ONE flipped name bit is enough.
The other seat's 838 probably include such name flips (my reasoning: 570 + 270 is about 838), so M on their table should lose about 270, not 0.
None of this is worse than today.

**The one condition more:** in `entry_alone`, where the inode does not say exactly the name, ask also that `leaf` stands once in the folder. The same list
answers it, so no read is added, and the crate refuses to make a name twice, so a sound volume is not touched. RAN as the last column. It has no kernel build.
The third row passes every guard that trusts an exact name, A too: the crate drops both entries of the name (`retain`). That belongs in the crate, not here.

### 3. `.new2` to `.new9`

- A person's file of those names is not removed or overwritten: only a name whose `stat` says "no such path" is taken (READ; RAN in the author's copy).
  One gap: `put_file` looks again and removes what it finds, so a file made by another task between the two calls would go. Milliseconds, and only while `.new` is damaged.
- "Eight cuts": needs a `.new` that stays damaged, and then eight power cuts, each inside one save of that same file. I do not expect a person to
  meet it. A person's own files of those names use up places too.
- What is seen: for settings, "Settings can't be saved yet" (a lasting state, said as a passing one); `cp -f` prints an error. The old file stays whole. The leftovers are visible in the folder.
- TextEdit and the shell saving over an existing file do not come this way.
- A `.new` that leads to a folder still blocks the saves, as today (L4 stands).

### 4. Anything else in the patch

Nothing outside those rules (READ). `rename_over` reads the source inode earlier than before; the orphan road asks both questions; the log line now says to copy
the file out before a repair. Size row 135518, SR11170.

### 5. First boot from a stick, install onto an internal disk

**M**: on that version 7 disk it asks nothing extra of a sound file, stops every number flip I ran, and in no run lost more than no guard; the number check alone stops only the few flips that end the volume, and no guard stops none.

### Findings

- **HIGH H2.** One flipped bit in a NAME of the folder's list, with a sibling one bit away: M lets the save destroy the other file (270 of 270). As today, not worse. Cure: the condition above.
- **MEDIUM M4.** A flipped own folder number stops saves and deletion of that file for good, `USERS.DAT` included (192 of 192). Contents stay readable. The known price, as in A and B.
- LOW L7. 17 of 199 own-name flips are still refused: a stored length that grew.
- LOW L8. A failed read during the scan is reported as damage.
- LOW L9. The patch text should say that one name flip is enough.

Memory: every run of this look was started above 8 GB available.
