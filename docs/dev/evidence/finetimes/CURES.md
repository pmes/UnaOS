# The next step of the UnaFS inode record: times, mode, room, damage (design, no code)

Version 2 (the third text). It replaces the one at b5dac8b4f whole. Answered here: the two cold reads, `docs/dev/evidence/cloud-read/advcures/REPORT.md` ("A1" to
"A18") and `REPORT-2.md` ("B1" to "B14") on `exec-rmbp-advcures`, and the read of the seven code cures, `docs/dev/evidence/cloud-read/advtime/REPORT-2.md` ("F1" to "F8") on `exec-rmbp-advtime`. RUN = seen in a host program. READ = read in code. The rest is a proposal.
All numbers on the disk are little-endian. "The clock" is `clock::Now`; `sure` = a person or a time server set it.

## 1. In short

The first design patched each way a time could be lost. Both readers broke the patches. Version 2 takes away the causes, with three rules:

1. **An inode block has one check, over all of it.** It puts one flipped bit right. Anything worse makes the inode unreadable, for reading, access and repair alike. No field has a
   damaged state of its own.
2. **A root slot is valid only when its mark is whole too.** So the mark ("the last time given") is never lost while its commit stands, and is never worked out from files again.
3. **A write is never refused for the sake of the new bytes.** An old, over-full inode stays in its old form until it shrinks.

Gone with them: `ns_bad`, `bad_times`, `mark_low`, `mark_missing`, the rebuild from the other slot, the scan after damage, the round-ups, their cap, `lead`, the "no room" warnings, the refusal at the end
of the range, and the trailer that moves with what stands before it.

Volumes with today's `UNAFSNS1` and `UNAFSHS1` records are test images. The new build does not read either one: it sees whole seconds and no mark. Nothing is converted from them.

## 2. The seal of an inode block

The last 40 bytes of the block, at a fixed place, whatever stands before them:

| off in the block | len | field |
| ---: | ---: | :--- |
| 4056 | 8 | magic `"UNAFSEA1"` |
| 4064 | 12 | nanoseconds of ctime, mtime, atime, `u32` each, each < 1,000,000,000 |
| 4076 | 2 | mode (section 6) |
| 4078 | 2 | 0 |
| 4080 | 12 | 0 |
| 4092 | 4 | CRC-32C (reflected, polynomial 0x82F63B78, start and end inverted) of bytes 0..4092 |

**Opening a block.** Work out the check. (a) It fits: good. (b) It does not, but turning exactly one bit of the 4,096 bytes makes it fit AND the magic is then there: the bit is turned back in RAM, logged once a mount by
inode and name, listed by `fsck` as `mended`; the next write, or `--repair`, writes it right. (c) Neither, and the magic is there: **damaged**. (d) Neither, and no magic: an inode in the old form if the volume may still hold some (section 4),
otherwise damaged. A good check over a value the table forbids (a 0 that is not 0, nanoseconds past the second, section 6's rule) is damaged too.

RUN (`seal_model.rs.txt`, output beside it): all 32,768 single flips of a block are put right, the check's and the magic's own bits included; of 199,993 double flips none was
taken for good or for a single one. (The polynomial has the factor x + 1, so an even number of flips can never pass for one.) 15 us a check byte by byte on this laptop; with eight tables it should be a few.

**A damaged inode** is one whose `read_inode` answers an error. That is a state the tree already has, and all that follows from it is written:
* Reading, writing, renaming, its attributes: an error. Its owner row counts as in doubt, so access is refused to all but the kernel.
* `fsck` names it; a repair then writes nothing (SR10912), its blocks stay held.
  Nobody runs a repair by itself, but the INSTALLER runs the dry run on the copied volume and goes by its verdict (`install/unafsmirror.rs`), so that verdict is on the
  first boot's road. Run on the unpatched stage crate (`install_probe.out.txt`): none of 43 zeroed inode sectors was called clean; a zeroed block of a file's contents was. The
  check over the record does not mend that: only comparing the copy with its source does.
* **New:** its name can be deleted, or saved over. That releases its own block and nothing else (as SR10912 does for one read in part). The index entries left behind are scrubbed by the next repair, which can
  then also free the blocks, because every record is whole again.
* **New:** `unafs salvage <img> <inode> <out>` in the host tool reads what the lenient decoder can. It is for the person who holds the disk, not for a mounted system.

So a damaged mode never reads as writable and a damaged owner never as public: a damaged inode is not read at all. This is why the mode needs no record of its own (the seat's leaning 7, not taken: a second
check would give a file whose times are good and whose mode is not, and a rule for each such pair).

**Older builds** (READ). From SR154 on they stop at the parts they know and never look at the end of the block: whole seconds, no mode, no write (section 4's bit). A build with SR10912 would call the seal "bytes nobody read", so SR10913 adds: on a volume with
a ROCOMPAT bit it does not know, such bytes belong to a later build and are no damage. **exec-join must carry both.**

## 3. The mark, inside a valid slot

The root record keeps its 80 bytes. After it, in the same 512-byte slot:

| off in the slot | len | field |
| ---: | ---: | :--- |
| 80 | 8 | magic `"UNAFSHS2"` |
| 88 | 8 | `secs` |
| 96 | 4 | `ns` < 1,000,000,000 |
| 100 | 2 | bit 0 `ALLSEALED` (section 4); bits 1 to 15 are 0 |
| 102 | 14 | 0 |
| 116 | 4 | CRC-32C of bytes 0..116 of the slot |

**Which slot is valid**, in this order:
1. The check at 116 fits, or fits after one bit of bytes 0..120 is turned, and the magic at 80 is there: valid, with its mark. (Flags bit 33 must be set and the zeros be 0, else the slot is not valid.)
2. Otherwise the record's own check at 72 fits and flags bit 33 is NOT set: valid, no mark: a volume not adopted yet (section 4).
3. Otherwise the slot is **not valid**, the same as a record with a bad check today.

The mount and `Doubt::look` use this one function; `look` compares all 120 bytes. The mark a mount starts from is the mark of the slot it took.

* A slot that did not land whole is a commit that did not land. RUN in the model: a new slot over an old one, cut at each of 121 places, gave the old one, the new one or none, never a mix. The other slot
  is then taken, with its own mark and its own files. Such a commit was never answered as landed.
* The price: damage of two or more bits in the 40 new bytes of a landed slot costs that commit, as damage in the 80 does today. One bit costs nothing, in either part. That is better than today.
* **A generation is used once.** A slot write that answered an error burns its number: the next commit takes the next one. So no two attempts have the same 80 bytes.
* No commit reads a ctime to find the mark, and `fsck` does not compare the two. After a volume was brought back many files have a ctime above the mark, and that is right.

## 4. Taking a volume over ("adopting")

Flags bit 33, ROCOMPAT, `SEALED`: "this volume has a mark, and inodes may have seals". Builds from SR154 on that do not know it mount read-only. **A commit sets the bit exactly when it writes a mark**: both come from one
boolean, `adopted`, so neither can be there alone. It starts as "the mounted slot has a mark", becomes true when the scan below ends, and never goes back to false in a mount: an abandoned change does not touch it.

| bit 33 | mark | what it is |
| :--- | :--- | :--- |
| set | whole | go on |
| set | not whole | not a valid slot (section 3) |
| not set | (not looked at) | not adopted: made by an older build, or written by one from before SR154 |

A volume formatted by the new tools is adopted, and ALLSEALED, from its first commit. v3 to v6 volumes are never adopted; a v6 one can be after its migration to v7.

**Until it is adopted a volume is written in the old form**: whole seconds, no seal, no mark, no bit, no mode (`chmod` as today). So a commit in the middle of the scan has nothing half-done to write, and a power cut only means that the next mount starts the scan
again. This holds for the kernel's log and for every other write; nothing waits.

**The scan** runs on a mount that may write, 256 inodes at a time between other work, never in one hold. It takes the highest ctime, and every ctime given meanwhile counts too. A ctime is passed over when:
* the inode cannot be read or is damaged (it is named in the log; its time is of no use to anyone);
* the clock is `sure` and the ctime lies more than 86,400 s past it. The day-back rule would take the volume back from there at once;
* the clock is not `sure` and the ctime is 2100-01-01 (4,102,444,800) or later.

At the end: mark = the later of that and the last time given in this mount; `adopted` = true. The log says how many ctimes were passed over, and, when the clock is behind the highest one taken, by how much: "an older system wrote this volume; the
clock is 3,600 s behind its newest file; an edit made there meanwhile may look older than what was built from it".

*Why a bound is enough:* it only has to stop a damaged or foreign ctime from sending the volume to the year 9999. With a clock that is not sure the worst is 2099, and a sure clock or `times back` undoes that.
*Cost:* one read an inode, once in the life of a volume. Reckoned, not measured: 100,000 files 10 s at 0.1 ms, 8 min at 5 ms, in the background.

**ALLSEALED.** Every inode written on an adopted volume gets its seal. The others stay in the old form, readable, with today's risk. `fsck --repair` rewrites them, 256 to a commit, and when none is left the next commit sets bit 0 of the mark's word. From then on a block without a seal is
damaged and never "old". An inode whose seal does not fit (section 5) keeps the bit from being set, and is named.

**What cannot be cured.** A build from before SR154 ignores the bit, writes, and leaves the slot without it. What it wrote has whole seconds, no mode and its own clock. We see that it was there and say so; we cannot say which files.

## 5. Room, and rows stored apart

**The plan.** One function, `layout(inode)`, says which rows stay in the record and which go apart. The writer and every room charge (`replace_fresh_need`, `rename_over_need`) use it, so they cannot disagree.
Bound for record without pieces + meta trailer: `4096 - 1024 (spill trailer) - 40 (seal) - 56 (a ring apart) = 2,976` bytes.

1. A value over 256 bytes goes apart, as today.
2. Over the bound: rows go apart one by one until it fits. Next is always the row with the greatest **gain** = its bytes in the record less its bytes as a row apart (key + 8, + 8, + 48: one piece and the check below). Equal gains: the smaller key first, by bytes. A row that
   gains nothing never goes.
3. `owner`, `grants:*`, `name` and `fc` never go.
4. A row apart stays apart when the inode is rewritten for another reason. It is laid out anew only when it is set.

**When it does not fit all the same.** The rule compares with the inode as it was:
* A change that makes "record + meta trailer, after rule 2" larger and ends above the bound is refused (`InodeTooLarge`; for a grant: "this file has too many grants", about 30 of a 64-byte name).
* Any other change is written: taking a grant back, a save, a time, a move of pieces. With the seal if there are 40 bytes for it; without, in the old form, if there are not, and only if the inode had no seal before. (One that had a seal has room: it did not grow.)
* A longer name counts as a change that makes it larger. A rename to 255 bytes in a file with 30 grants is refused, by that rule.
* A ring of versions that leaves no room drops its oldest version until it fits, as the ring's own limits do.

**A check for a row apart.** Its list of pieces ends with one more: `logical_offset` = the length of the value, `length` = 0, `physical_block` = the CRC-32C of `inode id ‖ key ‖ stored bytes` as a `u64`. A piece of length 0 names no block, so every build
reads and frees such a row as before (READ: the reader, the release, the walk of `fsck` and of a snapshot all count blocks by `length`). A row without it is an older one and is believed as today. A bad check: the row is
unreadable. It can be set, removed, and goes with its file (SR10913, done now), and `fsck` names it. An archive writes the other rows and says which one it left out.

**Other readers of the map in place** (READ: `handlers/vein/src/vault.rs`, `tools/unafs_bench`) must ask `get_attribute` from this step on.

## 6. The mode

Bytes 4076..4078 of the seal. Bits 0 to 11 as Linux has them; bit 15 = given; bits 12 to 14 are 0; without bit 15 all are 0. Anything else is damaged (section 2).

* *Not given* is a true statement there, not damage: the seal is whole. It holds for old files and for files a native program makes. `stat` then shows today's guess (`linuxabi/dev.rs:58`), and nothing is refused.
* *Given:* `chmod`; and `open(O_CREAT)`, `mkdir` of a Linux program: its mode less the umask, always. `stat` shows the stored bits, all nine as given.
* `chmod` is a change of the record: new ctime, mtime stays, one commit. On an inode without room for the seal it answers ENOSPC; before the volume is adopted, as today.
* The bits never allow more than the owner row and the grants. Those are asked first.

**What read-only means.** Two questions that Linux keeps apart, and so do we:

| verb | asks | mode afterwards |
| :--- | :--- | :--- |
| a **change of contents**: write, truncate, open for writing, replace the contents, restore a version, and a **save** (`rename_over` that is told it is one) | the write bit of the FILE | the file's own, kept |
| a **move**: rename (over a file or not), delete, link | the right to write in the FOLDER; the file's bit is not asked | the moved file's own |

* A native save is a change of contents, however it is done. `put_file_atomic` and `put_store_atomic` write `<path>.new` and rename it over the old file; `rename_over` gets a word from its caller, `Save` or `Move`, with no default. `Save` asks the old file's write bit before anything is
  written, and in the same transaction carries over the old mode, as it carries the owner rows, unless the caller gives one. A person's `mv` and Linux's `rename` are `Move`.
* The crate's verbs that change contents are `write_data`, `truncate_data`, `replace_data`, `replace_fresh`, `rename_over(Save)`, `restore_version`. The kernel asks in one function before each; a new verb that changes contents calls it too. It is not put into `Want::Modify`, which attributes, times and grants ask as well.
* **Who is bound:** a native program or person whose name the verb carries. Every Linux program is user 0 today (`sys.rs:1457`), and user 0 may write a 0444 file. **The kernel** is not bound when it writes its own files; when it writes for a person it must pass that person, and the paths that pass the kernel's name for a person's save are to be listed
  and corrected in the same step.
* `execve` and `access(X_OK)`: a given mode needs one of the three x bits, for user 0 too. EACCES otherwise.
* `.geode` archives carry the mode as an attribute entry `una:mode` (an Int). The unpacker gives it to the file and stores no row. An older unpacker makes a row of it, which does nothing.
* FAT keeps one bit: 0444 sets read-only, 0644 clears it, another mode is EPERM.

## 7. The time that is given

One function gives every time, also under a clock of whole seconds (its `ns` is 0; the special case for it goes, A16):

1. The clock is `sure` and lies 86,400 s or more behind the mark: the clock's time. The mark goes back to it, and that is said.
2. The clock is past the mark: the clock's time.
3. Otherwise, and with no clock or its lock held: the mark + 1 ns. No mark at all (a volume not adopted yet): after the latest of the day the system was made, what the
   changed file, its folder and the root folder show, and every ctime the scan has taken so far (the first two are in code, SR10915).
4. A time past the **last time**, 9,223,372,035.999999999 s (in the year 2262), is given as the last time.

The time given becomes the mark. A change that is given up takes its mark with it: the next one starts from the mark of the last commit, or of what is staged (SR10916, in code). **Nothing is ever refused for a time.** The last time is the last second whose nanoseconds fit a signed 64-bit number, which is what ninja and others hold (from knowledge). A volume that stands there gives all changes one time, so deletes, the reclaim queue, the catalog and the mount
work, and a build cannot tell edits apart. Only a clock or a disk made so gets it there, and every mount says so until the volume is taken back. (The first design refused changes there; that also shut out deletes and mounts.) A mark or a stored second past it is read as the last time.

**Times a program sets** (`utimensat`, archives) never move the mark. They are cut to 0 .. the last time, as Linux cuts them to what a file system holds. **ctime cannot be set**: `set_times` loses that argument, and archives no longer restore it. A restored file was changed now.

## 8. Bringing a volume back (decided by the seat)

* By the clock: rule 1 above. By hand, for any difference: `times back <volume>`, by whoever may set the clock. It says what it costs and asks once: "New files will look older than those made in the wrong time, until these are made again. A build can miss an edit once. Go on?" No question on the
  screen at mount, only: "file times of this volume are 73 years ahead of the clock (2099-12-30); new files get that date. If the clock is right: times back <volume>", from 60 s on.
* What it does: a new ctime for the root folder, from the clock, in a commit of its own whose mark is that time.
* **That mark is the durable record.** Both readers showed that a scan, a repair and the other slot each undid it. None of the three works out a mark any more. The only scan left is of a volume that an older build has unlocked, and there a sure clock passes over everything more than a day ahead.
  An epoch number in each inode (the seat's leaning 1) would guard against a reader of old ctimes that no longer exists, so it is left out.
* It needs a clock that gives a time; a battery clock is one, since the person says it is right. With a change of someone else open or staged it answers "busy". On a volume not adopted yet: "not yet, the volume is still being read".
* A forged time server can send a volume forward and back (its answer is not signed). That is not mended here: the same server moves the clock for everything. The place is the clock: a step of more than a day from a server should need a person. For the seat.

## 9. Who may read: a row that is not there

Today (READ, and both readers): an object without an `owner` row takes the nearest folder's; with none up to the root it is public.

* Found and unreadable is a doubt and refuses all but the kernel: SR10913, done now, no format.
* Lost by damage: cannot happen unseen in a sealed inode. So "no row" is a true statement there.
* Never written: a file made and its owner row are one commit, always (the build without the split commit makes two today, `vfs.rs` 2306 to 2331).
* **The rule turned round:** on the native volume the kernel lays a `machine` row on `/` at every boot before any program runs. So there a walk that reaches the root and finds none is a doubt, not public. No flag is needed. On another volume (a stick, a foreign disk) no row anywhere still means public: that is what it is for.
* The seat's flag ("every inode under a home carries its owner") is not needed for safety with these. A file never is more open than its folder.

## 10. Every state, one answer

| question | answer |
| :--- | :--- |
| Over which bytes, in which order, are the checks? | The raw bytes of the block, 0..4092, and of the slot, 0..116. Nothing is put together first, but for a row apart: `u64` id, key bytes, stored bytes |
| A longer or shorter seal, a higher version? | There are none. A later form takes a new ROCOMPAT bit and a new magic |
| Reserved bytes not 0? | Damaged; in a slot: not valid |
| Bit and mark not together? | Section 4's table |
| Which commit is the first with a mark? | The first after the scan has ended, whatever it changes. With nothing to commit there is none, and the next mount scans again |
| A mount that writes nothing (`mount_view`, a read-only volume)? | No scan, no line about times. Seals are checked, a mended bit is mended in RAM |
| A file without room at the last time? | There are no round-ups, so nothing special |
| A block without a seal in a v7 volume? | Old form while ALLSEALED is not set; damaged when it is |
| "The largest row"? | Greatest gain, then the smaller key. The old block of a row set again is released in that commit |
| An inode over the bound with nothing to move? | Section 5: refused only when the change makes it larger |
| Several commits in one change (grow, migration)? | Each writes mark and bit by the same boolean |

| build | a volume of the new build | what it does to it |
| :--- | :--- | :--- |
| before SR154 | reads, whole seconds | writes, and unlocks it: adopted anew next time |
| SR154 to today | read-only, whole seconds, the guess for the mode, rows apart as ever | nothing |
| exec-join with SR10912 only | read-only; calls every inode with a seal unread | nothing, but refuses what has no row: needs SR10913 |
| the new one | | |

A consequence to know before it ships: a volume formatted or adopted by the new build can only be read by any system installed today, a home volume included.

## 11. The findings, one by one

| # | accepted? | the rule now |
| :--- | :--- | :--- |
| A1, B1 brought back, sent forward again | yes | no scan, repair or slot works out a mark; the mark in its commit is the record (3, 8). No epoch |
| A2 one bad ctime becomes the mark | yes | ctimes are read only when a volume is adopted, with a bound; ctime cannot be set (4, 7) |
| A3 the rebuild from the other slot | yes | there is no rebuild (3) |
| A4 a half scan made final | yes | old form until the scan has ended (4) |
| A5 the end refuses too much | yes | nothing is refused; pinned (7). Day-back is asked first |
| A6 65 of 224 flips unseen | yes | one check, fixed place, the magic under it (2) |
| A7, B2 damaged seconds or mode sealed as good | yes | a damaged inode is not read, so not written back (2) |
| A8 bit and mark part | yes | one boolean (4) |
| A9 a repair frees live blocks | yes | SR10912, in code; sealed inodes are also seen at any bit |
| A10 a visit from before SR154 | yes | the line says by how much, not "one second"; the unlocking is stated (4) |
| A11 the root's check names no commit | yes | the check covers record and mark; a generation is used once (3) |
| A12 a bad inode in the scan | yes | passed over and named (4) |
| A13 the other slot is not the commit before | yes | nothing asks that slot (3) |
| A14 24 fits, 28 does not | yes | a row moves; an over-full old inode keeps its old form and whole seconds (5) |
| A15 the end guards marks only | yes | set times are cut; the end is 2262 (7) |
| A16 a clock of whole seconds | yes | the same function (7) |
| A17 `lead` after a rebuild | yes | no `lead` |
| A18, B7 apart does not always make room | yes | by gain, ties by key (5) |
| F1 a changed file dated 2026-01-01 | yes | in code, SR10915; 7, rule 3 |
| F2 a change given up leaves the mark low | yes | in code, SR10916; 7 |
| F3 the count of round-ups is guessed | yes | no round-ups: the code of rule 4 of R7a (`whole`, `lead`, the cap, the three warnings, `no_room_under`) is deleted by this step and not mended before |
| F4 no round-up after a restart | yes | the same: every inode written on an adopted volume has its nanoseconds. Left: an old over-full inode (5), named by `fsck` |
| F5 kept versions take the last room | yes | the same: the seal's place is fixed, and the bound counts a ring apart (5) |
| F6 an equal truncate on FAT | yes | in code since f305fbe8f; its write error no longer fails the truncate, SR10914 |
| F7 the kernel's watchers compare seconds | yes | in code, SR10917 |
| F8 a day with no upper bound; two commits for a log | in part | the day comes from our own commit and a set clock takes it back; the second commit stays, a truncate is a change. ctime no longer rises by itself (no round-ups) |
| A(c) a time server may take a volume back | in part | not in the file system: a rule for the clock (8) |
| B3 a native save goes round read-only | yes | `Save` or `Move` (6) |
| B4 31 to 41 grants | yes | only what grows is refused (5) |
| B5 a damaged row apart locks its file | yes | SR10913 in code; a check per row (5) |
| B6 the owner row has no check | yes | the seal covers the record (2) |
| B8 restoring is a fifth way | yes | the list is the crate's verbs (6) |
| B9 the room charge | yes | one `layout` for both (5) |
| B10 a large ring | yes | the oldest version goes (5) |
| B11 `name` and `fc` | yes | never apart (5); unreadable is an error (SR10913) |
| B12 archives lose the mode | yes | `una:mode` (6). `migrate_k8_into` reads volumes that have no mode |
| B13 is a battery clock "set"? | yes | for `times back` it is a clock (8) |
| B14 `chmod` ENOSPC | yes | only an old inode with no 40 bytes; named by `fsck` (5, 6) |

**The seat's leanings not taken as given:** (1) no epoch, because nothing reads old ctimes any more; (3) neither rebuild, because a slot without its mark is not a slot; (4) no "scan owed" on the disk, because the missing bit says it; (7) no
separate record for the mode, because damage of any kind makes the inode unreadable, which is the most restrictive answer there is.

## 12. Tests

* Each of 32,768 bits of an inode block, in five shapes and in inode 4: contents, times, mode, rows and pieces come back right; `fsck` says `mended`; two flips: refused, never another value. Delete, save over, then repair: clean.
* Each of the 960 bits of a slot; the slot cut at every byte by a write that errs: the old or the new commit, `Doubt` agrees with the next mount, and the mark is that commit's.
* No clock, or its lock held, with and without a mark, in the middle of the scan; a change given up while a server's date is wrong.
* A volume brought back by the clock and by the command; then `fsck --repair`, a remount, a torn next commit: new files keep the clock's date each time.
* Adoption: cut after every commit of it; the log writing meanwhile; ctimes in 2099, 9999 and `u64::MAX`, with a sure clock, an unsure one and none; the bit stripped by hand.
* A mark at the last time: delete, reclaim at mount, snapshot drop and repair work; no program reads a negative time.
* `layout` at 2,975, 2,976 and 2,977 bytes; the reader's record of 23 rows moves 3; 41 grants: take one back, save, rename; the charge equals what is written.
* Each of the 4,096 modes; each of the six verbs on a 0444 file by a native person, a Linux program and the kernel; a native save keeps 0755; an archive there and back.
* Volumes with the bit under a build that does not know it: reads, refuses, not one byte changed; the owner walk answers as before.
