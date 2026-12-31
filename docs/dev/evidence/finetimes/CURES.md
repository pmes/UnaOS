# The next step of the UnaFS inode record: times, mode, room, damage (design, no code)

Version 3 (the fourth text). It answers the third cold read, `docs/dev/evidence/cloud-read/advcures/REPORT-3.md` ("C1" to "C17" = its findings 1 to 17); section 13 has the list. Answered before: the two cold reads, `docs/dev/evidence/cloud-read/advcures/REPORT.md` ("A1" to
"A18") and `REPORT-2.md` ("B1" to "B14") on `exec-rmbp-advcures`, and the read of the seven code cures, `docs/dev/evidence/cloud-read/advtime/REPORT-2.md` ("F1" to "F8") on `exec-rmbp-advtime`. RUN = seen in a host program. READ = read in code. The rest is a proposal.
All numbers on the disk are little-endian. "The clock" is `clock::Now`; `sure` = a person or a time server set it.

## 1. In short

The first design patched each way a time could be lost. Both readers broke the patches. Since version 2 it takes away the causes, with four rules:

1. **An inode block has one check, over all of it.** It puts one flipped bit right. Anything worse makes the inode unreadable, for reading, access and repair alike. No field has a
   damaged state of its own. (On a ciphered volume one bit of the medium is 16 bytes of the block: there nothing is put right, and a flip in the empty part takes the inode too.)
2. **A root slot is valid only when its mark is whole too.** So the mark ("the last time given") is never lost while its commit stands, and is never worked out from files again.
3. **A write is never refused for the sake of the new bytes.** An old, over-full inode stays in its old form until it shrinks.
4. **A volume is adopted by its first commit, not after a scan.** What the scan still owes is one bit on the disk.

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
inode and name, listed by `fsck` as `mended`; the next write, or `--repair`, writes it right. (c) Neither, and the magic is there: **damaged**. (d) Neither, and no magic: "without a seal", see below.
(e) It fits and the magic is not there: the same as (d); a block of the old form can fit by chance. A good check over a value the table forbids (a 0 that is not 0, nanoseconds past the second, section 6's rule) is damaged too.

RUN (`seal_model.rs.txt`, output beside it): all 32,768 single flips of a block are put right, the check's and the magic's own bits included; of 199,993 double flips none was
taken for good or for a single one. (The polynomial has the factor x + 1, so an even number of flips can never pass for one.) 15 us a check byte by byte on this laptop; with eight tables it should be a few.

**A block without a seal** is judged by these rules, in this order:
1. The volume is `ALLSEALED` (section 4) and it is an inode of the live tree: it is in the old form only if its parts END PAST byte 4056, where a seal would have to be (and then the signs of rule 2 hold for it too). Otherwise it is damaged. So a sealed inode whose last sector is lost is damaged, for
   what is left of it ends before 4056, or ends in the middle of a part.
2. Else (a volume that still owes the scan, or an inode that only a snapshot holds) it is in the old form, and damaged when one of these holds (SR10912, in code, `unafs-records.md` §R3):
   the record does not parse; its pieces are not in rising order, or one has length 0 or block 0; behind the last part stand two or more bytes that are not 0, of no known part; it is a folder or an inode 1 to 4 and its pieces do not cover its size;
   or the volume's books name the inode (a folder entry, the map) and nothing is there.
3. A hole in a file is no damage by itself, for programs make holes. But when blocks are counted that no record names, every file with a hole, or an end, where they can have been is in doubt too, and a repair lowers no count (in code).

A seal says that the block is as it was written. It does not say that what was in the old form before was right: nobody can (A7).

**A damaged inode** is one whose `read_inode` answers an error. That is a state the tree already has, and all that follows from it is written:
* Reading, writing, renaming, its attributes: an error. Its owner row counts as in doubt, so access is refused to all but the kernel.
* `fsck` names it; a repair then writes nothing (SR10912), its blocks stay held.
  Nobody runs a repair by itself, but the INSTALLER runs the dry run on the copied volume and goes by its verdict (`install/unafsmirror.rs`), so that verdict is on the
  first boot's road. Run on the unpatched stage crate (`install_probe.out.txt`): none of 43 zeroed inode sectors was called clean; a zeroed block of a file's contents was. The
  check over the record does not mend that: only comparing the copy with its source does.
* **Who may take it away.** Whose it is cannot be read, so it fails closed: a person's delete, save over it, move or `chmod` is refused, with "this file is damaged; an administrator can take it away". An administrator (and the kernel) can delete it. That releases its
  own block and nothing else. There is no save over a damaged file, for anyone: the new one would need an owner, and the folder's row can make a private file readable. After the delete a new file is an ordinary new file.
* **What a person decides** is in code (`repair_with`; `fsck --repair --accept / --forget / --forget-snapshot`): no block is released on the word of a damaged record.
* **A damaged folder** is not deleted: its files would lose their way. **New:** the repair makes it anew, empty and owned by the kernel, and puts into it every inode whose trailer names it as parent, under the name in that trailer. Inode 1 is made anew the same
  way. Inode 2 (catalog) is built again from the inodes, inode 4 (reclaim queue) is made empty, inode 3 (snapshot list) empty when the person says `--forget-snapshot all`. Blocks that then have no owner are freed by that repair, when no other record is in doubt.
* **A snapshot.** Its inodes in the old form stay in the old form, whatever the bit says; a repair never rewrites them. A damaged one is named with its snapshot. The snapshot can be dropped or forgotten: the damaged inode releases its own block only (in code).
* **A block put right** (`mended`) is not clean, and a repair writes it only when nothing else on the volume is damaged. The log names the bit's place: three flips can look like one (the reader: 70 of 6 million draws).
* **New:** `unafs salvage <img> <inode> <out>` in the host tool reads what the lenient decoder can. It is for the person who holds the disk, not for a mounted system.

So on an ALLSEALED volume a damaged mode never reads as writable and a damaged owner never as public: a damaged inode is not read at all. This is why the mode needs no record of its own (the seat's leaning 7, not taken: a second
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
| 100 | 2 | bit 0 `ALLSEALED`, bit 1 `OWED` (section 4), never both; bits 2 to 15 are 0 |
| 102 | 14 | 0 |
| 116 | 4 | CRC-32C of bytes 0..116 of the slot |

**Which slot is valid**, in this order:
1. The check at 116 fits, or fits after one bit of bytes 0..120 is turned, and the magic at 80 is there: valid, with its mark. (Flags bit 33 must be set and the zeros be 0, else the slot is not valid.)
2. Otherwise the record's own check at 72 fits and flags bit 33 is NOT set: valid, no mark: a volume not adopted yet (section 4).
3. Otherwise the slot is **not valid**, the same as a record with a bad check today.

The mount and `Doubt::look` use this one function; `look` compares all 120 bytes, after the one bit is put right, as the mount does. The mark a mount starts from is the mark of the slot it took.

* A slot that did not land whole is a commit that did not land. RUN in the model: a new slot over an old one, cut at each of 121 places, gave the old one, the new one or none, never a mix. The other slot
  is then taken, with its own mark and its own files. Such a commit was never answered as landed.
* The price: damage of two or more bits in the 40 new bytes of a landed slot costs that commit, as damage in the 80 does today. When a mount takes the older slot because the newer one is not valid, one line in the log says that the last change is lost. One bit costs nothing, in either part; on a ciphered volume it costs the commit (1,024 bits of the sector against 640 today).
* **A generation is used once.** A slot write that answered an error burns its number: the next commit of this mount takes the next one. (Across a restart it can come again; the check covers the mark, so nothing mixes.)
* No commit reads a ctime to find the mark, and `fsck` does not compare the two. After a volume was brought back many files have a ctime above the mark, and that is right.

## 4. Taking a volume over ("adopting")

Flags bit 33, ROCOMPAT, `SEALED`: "this volume has a mark, and inodes may have seals". Builds from SR154 on that do not know it mount read-only.

**Every commit of the new build on a v7 volume writes the bit and a mark**, from the first one on. So there is no time in which new files are written in the old form, and no half state. A new seal is written on every inode that has room; one that had a seal keeps it.

| bit 33 | mark | what it is |
| :--- | :--- | :--- |
| set | whole, `ALLSEALED` | everything is done |
| set | whole, `OWED` | adopted, but old times and old inodes are not all seen yet: the scan runs |
| set | not whole | not a valid slot (section 3) |
| not set | (not looked at) | never adopted, or written since by a build from before SR154: the first commit adopts it, with `OWED` |

The state is read again from the disk after a `reload`. A volume formatted by the new tools is `ALLSEALED` from its first commit. v3 to v6 volumes are never adopted and keep whole seconds and no mode; the mount says so once: "a build on this volume can miss an edit".

**The scan** runs on a mount that may write while `OWED` stands, 256 inodes to a commit, so that no hold is long and little is lost when it is cut (the number is a choice). For each inode of the live tree:
* its ctime raises the mark if it is above it. Not when the inode is damaged (it is named), and not when the ctime is 2100-01-01 or later, or more than 86,400 s past a `sure` clock: then the inode gets a NEW ctime, the mark's next. So a false date is gone from the volume and cannot come back;
* an inode without a seal is written with one, its times as they are, if it has room. One without room is named.

When all are seen, the next commit sets `ALLSEALED` and clears `OWED`. A power cut leaves `OWED`, and the next mount scans again; what is sealed is only read. On a full disk it stops and says so. Snapshots keep the old blocks, so with one the scan can take a block an inode (100,000 files: 400 MB): it stops when less than a tenth of the volume is free.

**Until the scan is over** a time is never below what the mark, the changed file, its folder and the root folder show (section 7, rule 3; also with a clock). Not known is a ctime elsewhere that is above all of these: one line says, at the START, "file times of this volume are being read;
until then a build can miss an edit if the clock is behind", with the number of seconds once it is known.
*Cost:* a read an inode, and once a write. Reckoned, not measured: 100,000 files some minutes to half an hour, in the background, once in the life of a volume.

**What cannot be cured.** A build from before SR154 ignores the bit, writes, and leaves the slot without it. What it wrote has whole seconds, no mode and its own clock. We see that it was there and say so; we cannot say which files. The scan runs again. After `times back` or the clock's day-back no false ctime is left for it to find (section 8), so that visit does not send the volume forward again (A1).

## 5. Room, and rows stored apart

**The plan.** One function, `layout(inode)`, says which rows stay in the record and which go apart. The writer and every room charge (`replace_fresh_need`, `rename_over_need`) use it, so they cannot disagree.
Bound for record without pieces + meta trailer: `4096 - 1024 (spill trailer) - 40 (seal) - 56 (a ring apart) = 2,976` bytes.

1. `owner`, `grants:*`, `name` and `fc` never go apart, `name` up to 765 bytes (255 characters of FAT). One that an older build put apart is read there (`name`: in code, SR10913).
2. Any other value over 256 bytes goes apart, as today.
3. Over the bound: rows go apart one by one until it fits. Next is always the row with the greatest **gain** = its bytes in the record less its bytes as a row apart (key + 8, + 8, + 48: one piece and the check below). Equal gains: the smaller key first, by bytes. A row that
   gains nothing never goes.
4. A row apart stays apart when the inode is rewritten for another reason. It is laid out anew only when it is set.

**When it does not fit all the same.** The rule compares with the inode as it was; **in a save over a file that is the OLD file of that name**, not the `.new` one:
* A change that makes "record + meta trailer, after rule 3" larger and ends above the bound is refused (`InodeTooLarge`; for a grant: "this file has too many grants", about 30 of a 64-byte name).
* Any other change is written: taking a grant back, a save, a time, a move of pieces. With the seal if there are 40 bytes for it; without, in the old form, if there are not. That is only so when its parts end past byte 4056, so rule 1 of section 2 still tells it from damage. A save of a file with 31 to 41 grants is therefore written, with a seal while 40 bytes are left.
* A longer name counts as a change that makes it larger. A rename to 255 bytes in a file with 30 grants is refused, by that rule.
* A ring of versions that leaves no room drops its oldest version until it fits, in a save only, and the log says it. A `chmod`, a rename or a time never drops one: there the inode loses its seal instead, as above.

**A check for a row apart.** Its list of pieces ends with one more: `logical_offset` = the length of the value, `length` = 0, `physical_block` = the CRC-32C of `inode id ‖ key ‖ stored bytes` as a `u64`. A piece of length 0 names no block, so every build
reads and frees such a row as before. The new code must take the last piece with a LENGTH as the row's end; `fsck.rs` looks behind the last piece of any kind today (READ: the reader, the release, the walk of `fsck` and of a snapshot all count blocks by `length`). A row without it is an older one and is believed as today. A bad check: the row is
unreadable. It can be set, removed, and goes with its file (SR10913, done now), and `fsck` names it. An archive writes the other rows and says which one it left out.

**Other readers of the map in place** (READ: `handlers/vein/src/vault.rs`, `tools/unafs_bench`) must ask `get_attribute` from this step on.

## 6. The mode

Bytes 4076..4078 of the seal. Bits 0 to 11 as Linux has them; bit 15 = given; bits 12 to 14 are 0; without bit 15 all are 0. Anything else is damaged (section 2).

* *Not given* is a true statement there, not damage: the seal is whole. It holds for old files and for files a native program makes. `stat` then shows today's guess (`linuxabi/dev.rs:58`), and nothing is refused.
* *Given:* `chmod`; and `open(O_CREAT)`, `mkdir` of a Linux program: its mode less the umask, always. `stat` shows the stored bits, all nine as given.
* `chmod` is a change of the record: new ctime, mtime stays, one commit. On an inode without room for the seal it answers ENOSPC; on v3 to v6, as today.
* The bits never allow more than the owner row and the grants. Those are asked first.

**What read-only means.** Two questions that Linux keeps apart, and so do we:

| verb | asks | mode afterwards |
| :--- | :--- | :--- |
| a **change of contents**: write, truncate, open for writing, replace the contents, restore a version, and a **save** (`rename_over` that is told it is one) | the write bit of the FILE | the file's own, kept |
| a **move**: rename (over a file or not), delete, link | the right to write in the FOLDER; the file's bit is not asked | the moved file's own |

* A native save is a change of contents, however it is done. `put_file_atomic` and `put_store_atomic` write `<path>.new` and rename it over the old file; `rename_over` gets a word from its caller, `Save` or `Move`, with no default. The caller asks the old file's write bit before it writes `<path>.new` (`put_swapped`), and `Save` asks it again in
  its own hold, and in the same transaction carries over the old mode, as it carries the owner rows, unless the caller gives one. The word that `rename_over` takes today (`Keep`: whether a version is kept) stays beside it; the two are asked apart. A native program that makes its own temporary file and renames it is a `Move`, as on Linux: 0444 does not stop it. A person's `mv` and Linux's `rename` are `Move`.
* The crate's verbs that change contents are `write_data`, `truncate_data`, `replace_data`, `replace_fresh`, `rename_over(Save)`, `restore_version`. The kernel asks in one function when the file is OPENED for writing, as Linux does, and before a verb that takes a path; a handle that is open writes on after a `chmod` to 0444; a new verb that changes contents calls it too. It is not put into `Want::Modify`, which attributes, times and grants ask as well.
* **Who is bound:** a native program or person whose name the verb carries. Every Linux program is user 0 today (`sys.rs:1457`), and user 0 may write a 0444 file. **The kernel** is not bound when it writes its own files; when it writes for a person it must pass that person, and the paths that pass the kernel's name for a person's save are to be listed
  and corrected in the same step.
* `execve` and `access(X_OK)`: a given mode needs one of the three x bits, for user 0 too. EACCES otherwise.
* `.geode` archives carry the mode as an attribute entry `una:mode` (an Int). The unpacker gives it to the file and stores no row. An older unpacker makes a row of it, which does nothing.
* FAT keeps one bit: 0444 sets read-only, 0644 clears it, another mode is EPERM.

## 7. The time that is given

One function gives every time, also under a clock of whole seconds (its `ns` is 0; the special case for it goes, A16):

1. The clock is `sure` and lies 86,400 s or more behind the mark: the clock's time. The mark goes back to it, and that is said.
2. The clock is past the mark: the clock's time.
3. Otherwise, and with no clock or its lock held: the mark + 1,000 ns. With the lock held the mark is first raised to the last reading of this mount. While `OWED` stands, or with no mark, the time is also past the ctimes (not the mtimes: a program sets those) below 2100
   of the changed file, its folder and the root folder, and past the day the system was made. This holds before rule 2 as well, so a clock an hour behind does not give an edit a time below the file's own.
4. A time past the **last time**, 9,223,372,035.999999999 s (in the year 2262), is given as the last time.

The time given becomes the mark. A change that is given up takes its mark with it: the next one starts from the mark of the last commit, or of what is staged. SR10916, in code, does this for a mark that went back, and for one that lies a day or more past the clock; a smaller step goes on, because a program can have read that time. **Nothing is ever refused for a time.** The last time is the last second whose nanoseconds fit a signed 64-bit number, which is what ninja and others hold (from knowledge). A volume that stands there gives all changes one time, so deletes, the reclaim queue, the catalog and the mount
work, and a build cannot tell edits apart. Only a clock or a disk made so gets it there, and every mount says so until the volume is taken back. (The first design refused changes there; that also shut out deletes and mounts.) A mark or a stored second past it is read as the last time.

**One volume only.** The order holds inside a volume. A build with its source on one and its output on another (or on FAT) is right only when neither is ahead of the clock. **Steps of 1 ns**: while a volume is ahead of the clock its times are 1 ns apart, and a program that keeps microseconds or a 64-bit float takes them for equal.
Step 1,000 ns instead: it costs 1 ms for 1,000 changes and cures both.

**Times a program sets** (`utimensat`, archives) never move the mark. They are cut to 0 .. the last time, as Linux cuts them to what a file system holds. **ctime cannot be set**: `set_times` loses that argument, and archives no longer restore it. A restored file was changed now.

## 8. Bringing a volume back (decided by the seat)

* By the clock: rule 1 above. By hand, for any difference: `times back <volume>`, by whoever may set the clock. It says what it costs and asks once: "New files will look older than those made in the wrong time, until these are made again. A build can miss an edit once. Go on?" No question on the
  screen at mount, only: "file times of this volume are 73 years ahead of the clock (2099-12-30); new files get that date. If the clock is right: times back <volume>", from 60 s on.
* What it does: every inode of the live tree whose ctime is past the clock gets the clock's time as ctime, 256 to a commit, and then the mark is the clock's, in a commit of its own. Cut before that last commit, nothing has gone back, and the command is given again. Rule 1 of section 7 takes the mark back at once and sets `OWED`,
  and the scan does the same to the ctimes. mtimes stay: they are a program's. So the message says: "delete what was built in the wrong time".
* **That mark is the durable record**, and no ctime is left that says otherwise. So no epoch number is needed: the first place where it was missed (the scan with a battery clock after a visit from before SR154) finds nothing ahead; the second (a set mtime taken for the mark) is closed by asking ctimes only.
* It needs a clock that gives a time; a battery clock is one, since the person says it is right. With a change of someone else open or staged it answers "busy". While `OWED` stands: "not yet, the volume is still being read".
* **A time server** (the rule is REPORT-3's; the owner decides, `OWED.md`): its answer makes the clock `sure` only if it lies less than 86,400 s from the running clock or, when none runs, not before the latest mark of any mounted volume. Another answer may move the clock shown, but is not `sure`: no volume goes back for it. A person who sets or
  confirms the time makes it `sure`. The 86,400 s here, in the scan and in rule 1 are one constant. Not caught: a first answer too far ahead on a machine without a battery.

## 9. Who may read: a row that is not there

Today (READ, and both readers): an object without an `owner` row takes the nearest folder's; with none up to the root it is public.

* Found and unreadable is a doubt and refuses all but the kernel: SR10913, done now, no format.
* Lost by damage: cannot happen unseen in a sealed inode. So "no row" is a true statement there.
* Never written: a file made and its owner row are one commit, always (the build without the split commit makes two today, `vfs.rs` 2306 to 2331).
* **The rule turned round:** on the native volume the kernel lays a `machine` row on `/` at every boot before any program runs. So there a walk that reaches the root and finds none is a doubt, not public (NOT built; the code says public). The native volume is the one the system runs from. If the row cannot be laid on a root that may not be written, the walk stays public there, and the log says so. No flag is needed. On another volume (a stick, a foreign disk) no row anywhere still means public: that is what it is for.
* The seat's flag ("every inode under a home carries its owner") is not needed for safety with these. A file WITHOUT rows is never more open than its folder; one with grants of its own can be.

## 10. Every state, one answer

| question | answer |
| :--- | :--- |
| Over which bytes, in which order, are the checks? | The raw bytes of the block, 0..4092, and of the slot, 0..116. Nothing is put together first, but for a row apart: `u64` id, key bytes, stored bytes |
| A longer or shorter seal, a higher version? | There are none. The next change of the seal or the slot is INCOMPAT: this build would take the new ones for damage. The spare bytes are 0 and are not for later use |
| Reserved bytes not 0? | Damaged; in a slot: not valid |
| Bit and mark not together? | Section 4's table |
| Which commit is the first with a mark? | The first of the new build, whatever it changes |
| A mount that writes nothing (`mount_view`, a read-only volume)? | No scan, no line about times. Seals are checked, a mended bit is mended in RAM |
| A file without room at the last time? | There are no round-ups, so nothing special |
| A block without a seal in a v7 volume? | Section 2, rules 1 to 3 |
| "The largest row"? | Greatest gain, then the smaller key. The old block of a row set again is released in that commit |
| An inode over the bound with nothing to move? | Section 5: refused only when the change makes it larger |
| Several commits in one change (grow, migration)? | Each writes mark and bit |
| Is a volume with a mended block clean? | No |
| The scan seals an inode: its times? | As they were, but for a false ctime (section 4) |
| Is an unsealed inode staged with the last commit of the scan? | Not possible: every inode the new build writes has its seal, or its parts end past 4056 |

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

**The seat's leanings not taken as given:** (1) no epoch, because no false ctime is left behind (8); (3) neither rebuild, because a slot without its mark is not a slot; (7) no separate record for the mode, because damage of any kind makes the inode unreadable. (4), a sign on the disk that a scan is owed, is now
taken: without it the first commits had to be written in the old form, which lost modes and edits (C3).

## 12. Tests

* Each of 32,768 bits of an inode block, in five shapes and in inode 4: contents, times, mode, rows and pieces come back right; `fsck` says `mended`; two flips: refused, never another value. Delete, save over, then repair: clean.
* Each of the 960 bits of a slot; the slot cut at every byte by a write that errs: the old or the new commit, `Doubt` agrees with the next mount, and the mark is that commit's.
* No clock, or its lock held, with and without a mark, in the middle of the scan; a change given up while a server's date is wrong.
* A volume brought back by the clock and by the command; then `fsck --repair`, a remount, a torn next commit: new files keep the clock's date each time.
* Adoption: cut after every commit of it; a sealed 0444 file saved in the middle of it keeps seal and mode; the log writing meanwhile; ctimes in 2099, 9999 and `u64::MAX`, with a sure clock, an unsure one and none; the bit stripped by hand.
* A mark at the last time: delete, reclaim at mount, snapshot drop and repair work; no program reads a negative time.
* `layout` at 2,975, 2,976 and 2,977 bytes; the reader's record of 23 rows moves 3; 41 grants: take one back, save, rename; the charge equals what is written.
* Each of the 4,096 modes; each of the six verbs on a 0444 file by a native person, a Linux program and the kernel; a native save keeps 0755; an archive there and back.
* The last sector, and the last 40 bytes, of every shape of inode zeroed: with `ALLSEALED` damaged, never old; an over-full one is still old.
* A damaged file, folder and inodes 1 to 4: who may delete, what the folder made anew holds, and that no private file becomes readable.
* A snapshot of old-form inodes on an `ALLSEALED` volume: restore, drop, repair.
* Volumes with the bit under a build that does not know it: reads, refuses, not one byte changed; the owner walk answers as before.

## 13. The third read, one by one

| # | the rule now |
| :--- | :--- |
| C1 a repair frees live blocks; "damaged" without a seal | in code, SR10912; the three rules are in section 2 |
| C2 snapshots | old form for good; damaged ones named, dropped or forgotten (2). The first two in code |
| C3 before adoption | there is no such time: adopted by the first commit, `OWED` on the disk (4) |
| C4 who may delete, whose is the new one | an administrator; no save over it; folders and inodes 1 to 4 are made anew (2) |
| C5 a lost last sector | rule 1 of section 2. **Left:** while `OWED` stands, it reads as an old file: whole seconds and no mode. Its owner row stands at the front of the block, so it becomes writable for its owner, not readable for others. Accepted for the length of one scan |
| C6 31 to 41 grants | in a save the old file is "as it was" (5) |
| C7 a program's time becomes the mark | ctimes only (7). The code still takes both; it changes with this step |
| C8 one volume only | said; the held lock and the step of 1,000 ns (7) |
| C9 ciphered volumes | said (1, 3) |
| C10 a long `name` | rule 1 of section 5; in code for the reader |
| C11 history for 40 bytes | in a save only (5) |
| C12 a later form | INCOMPAT (10) |
| C13 three flips | a mended block is written last (2) |
| C14 section 9 | corrected there |
| C15, C16 `chmod` while open; asked too late | (6) |
| C17 a lost slot is not told | a log line (3) |
| A1, B1; A2; A7; A9; B2; B4; B11 (the open ones) | 4 and 8; 4; 2; 2; 2 and 4; 5; 5 |

**The seven sequences that still deceived a build tool:**

| # | now |
| :--- | :--- |
| 1 two changes in one second before adoption | closed on v7 (4). **Accepted** on v3 to v6: no place for more; said at the mount |
| 2 before adoption with the clock behind | closed for a file and its folder (7, rule 3). **Accepted** until the scan is over for an output elsewhere that is ahead of the clock; said at the start of the scan |
| 3 source and output on two volumes | **accepted**: two volumes share no mark, and FAT has 2 s. Said in section 7 |
| 4 a set time from before a day-back | **accepted**: a program may set any time. The message says to delete what was built |
| 5 an old over-full inode as source | **accepted**: 40 bytes are not there. The scan names it in the log, and `fsck` does |
| 6 microseconds or floats | closed by the step of 1,000 ns |
| 7 an old mtime by `cp -p`, an archive or a restored version | **accepted**: so on every system |
