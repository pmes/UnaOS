# The next step of the UnaFS inode record: times, mode, room, damage (design, no code)

Version 7 (the eighth text). It answers the seventh cold read, `docs/dev/evidence/cloud-read/advcures/REPORT-7.md` (section 17). Version 6 answered REPORT-6 ("G1" to "G6"; section 16). Version 5 answered REPORT-5 ("E1" to "E8"; section 15). Version 4 answered REPORT-4 ("D1" to "D10"; section 14) and the second look at the join patch. Version 3 answered REPORT-3 ("C1" to "C17"; section 13). The seventh read calls the step buildable as written, and section 8 with the change of one word, which is made. "In code" means at the commit that brings this version, on exec-finetimes; each such mark was held against the code. The time server's rule waits for the owner. Answered before: the two cold reads, `docs/dev/evidence/cloud-read/advcures/REPORT.md` ("A1" to
"A18") and `REPORT-2.md` ("B1" to "B14") on `exec-rmbp-advcures`, and the read of the seven code cures, `docs/dev/evidence/cloud-read/advtime/REPORT-2.md` ("F1" to "F8") on `exec-rmbp-advtime`. RUN = seen in a host program. READ = read in code. The rest is a proposal.
All numbers on the disk are little-endian. "The clock" is `clock::Now`; `sure` = a person or a time server set it.

## 1. In short

The first design patched each way a time could be lost. Both readers broke the patches. Since version 2 it takes away the causes, with four rules:

1. **An inode block has one check, over all of it.** It puts one flipped bit right. Anything worse makes the inode unreadable, for reading, access and repair alike. No field has a
   damaged state of its own. (On a ciphered volume one bit of the medium is 16 bytes of the block: there nothing is put right, and a flip in the empty part takes the inode too.)
2. **A root slot is valid only when its mark is whole too**, or when an older build wrote it, which leaves its own sign (section 3). So the mark ("the last time given") is never lost while its commit stands, and is never worked out from files again.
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
1. The volume is `ALLSEALED` (section 4) and it is an inode of the live tree, or of a snapshot not older than the generation in the mark (section 3): it is in the old form only if its parts END PAST byte 4056, where a seal would have to be (and then the signs of rule 2 hold for it too). Otherwise it is damaged. So a sealed inode whose last sector is lost is damaged, for
   what is left of it ends before 4056, or ends in the middle of a part.
2. Else (a volume that still owes the scan, or an inode of a snapshot older than that) it is in the old form, and damaged when one of these holds (in code, SR10912, `unafs-records.md` §R3):
   * the record does not parse, or its kind is not the one its folder's entry gives;
   * its pieces are not in rising order, or one has length 0 (but the LAST piece of a row stored apart, which is that row's check, section 5; NOT YET in code: it calls such a row damaged) or lies in block 0 or 1;
   * it names a block that another inode or the volume's own maps name, one past the volume, or, while another count would go down, one the map counts too low;
   * a row stored apart does not decode, or the version ledger says more versions than it has: only while blocks are counted that no record names;
   * two or more bytes that are not 0 stand 24 or more bytes behind the last part, AND a part can be missing. A folder or an inode 1 to 4 whose contents reach its size misses nothing; nor does any inode when every block in use has its owners. There the bytes are *stray*: no damage, not even "not clean",
     and the next write lays them over. **Not stray** is a change of a byte that some build reads (E7): the meta trailer with one bit of its magic flipped, which earlier builds do not find; the times trailer of today likewise; and two or more bytes that are not 0 in the 24 behind the last part, which can be a times trailer whose nanoseconds are lost. **A whole `UNAFSNS1` trailer is known and passed over** (magic, length 24, three values below 1,000,000,000): today's build writes one into every inode with fine times, and such a volume is sound and clean (G2). One that is not whole is torn, whichever of its words is wrong (in code): one bit of the magic or of the length word is put right and the nanoseconds are kept; a value past the second is taken as 0, the others are kept; anything more loses all three. The file stays open and nothing is held.
     Such an inode is *torn*: the bit is put right where it is one, nothing is held, the volume is not clean, and the repair or the next write lays the block down whole (in code);
   * the volume's books name it (a folder entry, the map) and nothing is there;
   * it is a folder or an inode 1 to 4 and its pieces do not cover its size, or its LIST does not end where its size ends. A sector of zeros reads as a list of none.
3. A hole in a file is no damage by itself, for programs make holes. But when blocks are counted that no record names, every file WITHOUT a seal that has a hole, or an end, where they can have been is in doubt too, and a repair lowers no count (in code). A sealed one is not (not yet in code, which knows no seal): its seal says that the hole was written so. So on an `ALLSEALED` volume a
   deleted damaged file no longer brings sound sparse files under suspicion; until then they are accepted in one command, which the tool prints whole.
4. **An inode that names a parent which does not name it**, nor any other folder does, is a finding (in code): the volume is not clean, nothing is held, and a repair puts the name back. Inodes of v3 to v5 volumes do not say whose child they are: there only the end of the list is looked at.

A seal says that the block is as it was written, ONCE. A write that the drive lost leaves the inode's own older block, whole and with a good seal, and neither the seal nor any rule here sees it (D7): a repair then frees what only the newer one named. Seen when the older one has another size, in a folder or by a missing name; else not. Accepted: the medium broke its word, and
only a check kept outside the block (in the map) would show it.

A seal does not say more than that. It does not say that what was in the old form before was right: nobody can (A7).

**A damaged inode** is one whose `read_inode` answers an error. That is a state the tree already has, and all that follows from it is written:
* Reading, writing, renaming, its attributes: an error. Its owner row counts as in doubt, so access is refused to all but the kernel.
* `fsck` names it; a repair without a person's word then writes nothing (SR10912), its blocks stay held. What ends each hold is in the table below.
  Nobody runs a repair by itself, but the INSTALLER runs the dry run on the copied volume and goes by its verdict (`install/unafsmirror.rs`), so that verdict is on the
  first boot's road. Run on the unpatched stage crate (`install_probe.out.txt`): none of 43 zeroed inode sectors was called clean; a zeroed block of a file's contents was. The
  check over the record does not mend that: only comparing the copy with its source does.
* **Who may take it away.** Whose it is cannot be read, so it fails closed: a person's delete, save over it, move or `chmod` is refused, with "this file is damaged; an administrator can take it away". An administrator (and the kernel) can delete it. That releases its
  own block and nothing else. There is no save over a damaged file, for anyone: the new one would need an owner, and the folder's row can make a private file readable. After the delete a new file is an ordinary new file.
* **Every hold has an act that ends it, but for the last row of the table** (in code, SR10912; `fsck --repair` with the word given, all of one volume in one command). No act releases a block on the word of a damaged record; the repair after it does, when nothing else is in doubt.

| what holds the repair | the act |
| :--- | :--- |
| a damaged file | `--forget <path>` (name and record go, its versions' row in the ledger too); `--accept <path>` if it parses and is good as it reads; or a plain delete by an administrator |
| the same, its name gone too | `--forget-inode <n>` |
| a file with a hole or a short end, beside blocks without an owner | `--accept <path>` |
| two files that name one block | `--forget` the wrong one |
| a block counted too low, its owner sound | `--accept` that owner. The count is NOT put right before a person has said so: it is the only sign that the owner's pointer may be the wrong one |
| a damaged folder, or its list | `--accept`: made anew, see below |
| a name without an inode | `--forget <path>` |
| a file its folder lost, whose name is taken | none needed: the repair names it `found-<n>`, or `found-<n>-2` and so on (in code) |
| inode 1 | `--accept-inode 1`: made anew |
| inode 2, the index | `--accept-inode 2`: built again from the inodes |
| inode 3, the list of snapshots | `--accept-inode 3`: its entries stay if only their count was wrong; else the snapshots are given up |
| inode 4, the queue and the version ledger | `--accept-inode 4`: empty; the ledger is counted again. The volume mounts all the same, and what is queued waits |
| a snapshot with a damaged inode or map | `--forget-snapshot <n>`, or dropping it |
| the inode map or the reference map itself does not load | none: the check ends with an error and nothing is written. Each leaf has a check on v7; the way is a copy of the disk |

* **A folder made anew** keeps its record if that could be read, else it is the kernel's until someone sets its owner. It holds what its list still gives; then rule 4 brings back every inode that names it, by the name it carries, or `found-<n>` if that is taken or too long to be stored (`found-<n>-2` and so on if that is taken too). A child whose folder is no more comes to the top folder the same way, and is the kernel's if it has no owner of
  its own. On v3 to v5 all inodes that no folder names come into it as `found-<n>`. On a stick a top folder made anew is shut to all but the kernel too: closed too far, never too open.
* **The top folder in doubt** refuses only what depends on it: a change directly in it, and objects with no owner row of their own or of a nearer folder. All else is read and written as before (in code), and the mount says it.
* **A snapshot** taken when all was sealed holds sealed inodes only, and one of them without a seal is damaged as in the live tree: a restore refuses it. In an older snapshot a sealed inode that lost its last sector cannot be told from an old one: a restore gives it back with whole seconds and no mode, so a 0444 file comes back writable for its owner. **Accepted**, and the restore from such a snapshot says that modes are not vouched for. Its inodes in the old form stay in the old form, whatever the bit says; a repair never rewrites them. A damaged one is named with its snapshot. The snapshot can be dropped or forgotten: the damaged inode releases its own block only (in code).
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
| 100 | 2 | bit 0 `ALLSEALED`, bit 1 `OWED` (section 4), never both; bit 2 `BACK` (section 8), with either; bits 3 to 15 are 0 |
| 102 | 8 | the generation of the commit that set `ALLSEALED`; 0 while that is clear |
| 110 | 6 | 0 |
| 116 | 4 | CRC-32C of bytes 0..116 of the slot |

**Which slot is valid**, in this order:
1. The check at 116 fits, or fits after one bit of bytes 0..120 is turned, and the magic at 80 is there: valid, with its mark. (The zeros must be 0, else the slot is not valid. Flags bit 33 may be clear: section 4.)
2. Otherwise the record's own check at 72 fits, flags bit 33 is NOT set, and bytes 80 to 120 are all 0, **but for at most one bit** (G1), or begin with `"UNAFSHS1"`: valid, no mark: a volume not adopted yet, or written by an older build since (section 4). Every older build lays the whole sector down, with zeros or its own mark there (READ, `root.rs`, `write_slot`; the reader: the same in all seven states of its history), so nothing else is one of theirs. The one bit is let pass because nobody read these bytes before: else a flip there would cost an old volume its last commit, and a freshly formatted one, which has one slot, its mount.
3. Otherwise the slot is **not valid**, the same as a record with a bad check today. So a broken mark is never taken for an older build's slot, with the bit set or clear (E2). The reader's model of the rule: 0 of 121 cuts of a new slot over a new one leave the new record without its mark. Over an older build's slot a few cuts do (1 over zeros, 8 over `UNAFSHS1`): that commit is then
   found without its mark, all its files whole; `look` calls it landed, as the next mount does. The other way round, an older build's slot torn over a new one can be whole for that build and not valid here (40 cuts): a commit it went on from is then dropped. Only where a drive tears a sector.

The mount and `Doubt::look` use this one function, and `look` answers as the next mount would: landed = that slot is valid and holds this commit's record, with its mark or without. The mark a mount starts from is the mark of the slot it took.

* A slot that did not land whole is a commit that did not land. RUN in the model: a new slot over an old one, cut at each of 121 places, gave the old one, the new one or none, never a mix. The other slot
  is then taken, with its own mark and its own files. Such a commit was never answered as landed.
* The price: damage of two or more bits in the 40 new bytes of a landed slot costs that commit, as damage in the 80 does today. When a mount takes the older slot because the newer one is not valid, one line in the log says that the last change is lost. One bit costs nothing, in either part, nor in the 40 zeros of an older build's slot (in a `UNAFSHS1` slot a flip in that magic costs the commit; those are test images, or a visit by a build of today); on a ciphered volume it costs the commit (1,024 bits of the sector against 640 today).
* **A generation is used once.** A slot write that answered an error burns its number: the next commit of this mount takes the next one. (Across a restart it can come again; the check covers the mark, so nothing mixes.)
* A commit reads no ctime to find the mark, but for the few of section 7, rule 3, while `OWED` stands. `fsck` does not compare the two: while `BACK` stands many files have a ctime above the mark.

## 4. Taking a volume over ("adopting")

Flags bit 33, ROCOMPAT, `SEALED`: "this volume holds what an older build would lose without a sign: a given mode". Builds from SR154 on that do not know it mount read-only. It is set by every commit that writes an inode with a given mode, whether the mode is new or was there (a repair, a rename, the scan); the scan sets it too when it only READS one; and `OWED` is not cleared before that commit has landed (E1). No build that knows it clears it. One from before SR154 does; then the scan finds the modes and sets it again. Until that scan is over a system from SR154 to today can still write,
and what it writes loses its mode; a `--repair` by it lays EVERY sealed inode down without its seal, so all modes of the volume are gone (RUN by the reader, 15 of 15). Hence the line at the mount after any such visit: "an older system has written on this disk; file permissions may be gone". So the scan first looks for modes, in one pass that only reads, and sets the bit when it finds the first (section 10, "Can a system").

**Every commit of the new build on a v7 volume writes a mark**, from the first one on. So there is no time in which new files are written in the old form, and no half state. A new seal is written on every inode that has room; one that had a seal keeps it.

| bit 33 | mark | what it is |
| :--- | :--- | :--- |
| either | whole, `ALLSEALED` | everything is done |
| either | whole, `OWED` | adopted, but old times and old inodes are not all seen yet: the scan runs |
| either | whole, neither | the times are seen, some inodes wait for room to be sealed |
| either | broken | not a valid slot (section 3) |
| not set | none, and the bytes are 0 or `UNAFSHS1` | never adopted, or written since by an older build: the first commit adopts it, with `OWED` |

The state is read again from the disk after a `reload`. A volume formatted by the new tools is `ALLSEALED` from its first commit. v3 to v6 volumes are never adopted and keep whole seconds and no mode; the mount says so once: "a build on this volume can miss an edit".

**The scan** runs on a mount that may write while `OWED` stands, 256 inodes to a commit, so that no hold is long and little is lost when it is cut (the number is a choice). For each inode of the live tree:
* its ctime raises the mark if it is above it. **Not while `BACK` stands**: then the scan raises nothing, for every true ctime was given before the mark went back to a right clock (E4; else each date less than a day ahead lifts the mark a little, and the next is again less than a day ahead). Not when the inode is damaged (it is named), and not when the ctime is 2100-01-01 or later, or more than 86,400 s past a `sure` clock: then it is a **false date**, passed over and counted, and the log says so and names `times back`: the date stays on the disk, and a later scan under an unsure clock would take it. One function, `false_date(ctime)`, answers this for the scan and for the floor of section 7 (E5). The clock is not asked to judge a true date: a clock ten years low would rewrite them all. False dates are taken away by `BACK` only (section 8);
* an inode without a seal is written with one, its times as they are, if it has room. One without room is named.

When all are seen, the next commit sets `ALLSEALED` and clears `OWED`. A power cut leaves `OWED`, and the next mount scans again; what is sealed is only read. On a full disk it stops and says so. Snapshots keep the old blocks, so with one the scan can take a block an inode (100,000 files: 400 MB): the SEALING stops when less than a tenth of the volume is free. The reading goes on to the end: then `OWED` is cleared, `ALLSEALED` is not set, and the sealing goes on when there is room. Both bits clear means: marks good, some inodes not sealed.

**Until the scan is over** a time is never below what the mark, the changed file, its folder and the root folder show (section 7, rule 3; also with a clock). Not known is a ctime elsewhere that is above all of these: one line says, at the START, "file times of this volume are being read;
until then a build can miss an edit if the clock is behind", with the number of seconds once it is known.
*Cost:* a read an inode, two on a volume without modes (the pass that looks for them), and once a write. Reckoned, not measured: 100,000 files some minutes to half an hour, in the background: once in the life of a volume, and again after each visit of an older system that wrote.

**What cannot be cured.** A build from before SR154 ignores the bit, writes, and leaves the slot without it; one from SR154 to today does so while the bit is clear. What it wrote has whole seconds, no mode and its own clock. We see that it was there and say so; we cannot say which files. The scan runs again. After `times back` or the clock's day-back `BACK` stands until no false ctime is left; a visit in the middle of that removes the bit with the mark, and the volume can go forward once more. The mount says that an older system has written, and that file permissions may be gone (section 3 tells the visit for certain), and the command is given again.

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
* A ring of versions that leaves no room drops its oldest version until it fits, in a save only, and the log says it. A `chmod`, a rename or a time never drops one: there an inode without a given mode loses its seal instead, as above. **An inode with a given mode is never written without its seal**: the change is refused with ENOSPC, as `chmod` answers (D9).

**A check for a row apart.** Its list of pieces ends with one more: `logical_offset` = the length of the value, `length` = 0, `physical_block` = the CRC-32C of `inode id ‖ key ‖ stored bytes` as a `u64`. A piece of length 0 names no block, so every build
reads such a row as before. The code of today calls it damaged (D5), so the change to `Inode::rising` for a row's last piece, and to the walk, belongs to the same commit as the check itself (READ: the reader, the release, the walk of `fsck` and of a snapshot all count blocks by `length`). A row without it is an older one and is believed as today. A bad check: the row is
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

1. The clock is `sure` and lies 86,400 s or more behind the mark: the clock's time. The mark goes back to it and `BACK` is set, in this commit, and that is said, with the words of `times back` (section 8).
2. The clock is past the mark: the clock's time.
3. Otherwise, and with no clock or its lock held: the mark + 1,000 ns. With the lock held the mark is first raised to the last reading of this mount. While `OWED` stands, or with no mark, and `BACK` does not, the time is also past the ctimes (not the mtimes: a program sets those) of the changed file, its folder and the root folder, but for those that are false dates by section 4's function (E5), and past the day the system was made. This holds before rule 2 as well, so a clock an hour behind does not give an edit a time below the file's own.
4. A time past the **last time**, 9,223,372,035.999999999 s (in the year 2262), is given as the last time.

The time given becomes the mark. A change that is given up takes its mark with it: the next one starts from the mark of the last commit, or of what is staged. SR10916, in code, does this for a mark that went back, and for one that lies a day or more past the clock and was not just asked for by the change that begins; a smaller step goes on, because a program can have read that time. **Nothing is ever refused for a time.** The last time is the last second whose nanoseconds fit a signed 64-bit number, which is what ninja and others hold (from knowledge). A volume that stands there gives all changes one time, so deletes, the reclaim queue, the catalog and the mount
work, and a build cannot tell edits apart. Only a clock or a disk made so gets it there, and every mount says so until the volume is taken back. (The first design refused changes there; that also shut out deletes and mounts.) A mark or a stored second past it is read as the last time.

**One volume only.** The order holds inside a volume. A build with its source on one and its output on another (or on FAT) is right only when neither is ahead of the clock. **Steps of 1 ns**: while a volume is ahead of the clock its times are 1 ns apart, and a program that keeps microseconds or a 64-bit float takes them for equal.
Step 1,000 ns instead: it costs 1 ms for 1,000 changes and cures both.

**`utimensat`** takes "now" inside its own change, from the changed file (`stamp_of`): asked for before it, the time belongs to no change yet. (`meta.rs:106` calls `stamp()`; the need is in OWED.md. Since D4 the crate takes a time handed back for one in use.)

**Times a program sets** (`utimensat`, archives) never move the mark. They are cut to 0 .. the last time, as Linux cuts them to what a file system holds. **ctime cannot be set**: `set_times` loses that argument, and archives no longer restore it. A restored file was changed now.

## 8. Bringing a volume back (decided by the seat)

* By the clock: rule 1 above. By hand, for any difference: `times back <volume>`, by whoever may set the clock. It says what it costs and asks once: "New files will look older than those made in the wrong time, until these are made again. A build can miss an edit once. Go on?" No question on the
  screen at mount, only: "file times of this volume are 73 years ahead of the clock (2099-12-30); new files get that date. If the clock is right: times back <volume>", from 60 s on.
* What it does: ONE commit, with the clock's time as mark and `BACK` set. Rule 1 of section 7 does the same. From that commit on every change has the clock's time.
* **While `BACK` stands** a ctime that lies 86,400 s or more past the mark is false, under any clock or none: it raises no mark, it is no floor for rule 3, and the scan gives its inode a new ctime, the mark's next, 256 to a commit. An inode that is written for another reason gets a new ctime anyway. `ALLSEALED` stays set meanwhile. When the scan has seen every inode of the live tree, a commit clears `BACK`.
  A ctime less than a day past the mark stays: it is late by less than a day, and soon passed.
* Cut anywhere: `BACK` is on the disk, and the next mount goes on. With an unsure clock too: the bit judges, not the clock. If the mark itself is then moved forward by a clock (rule 2), ctimes between are no longer "past the mark by a day": they are then in the past, and true or false they mislead nobody. A clock that jumps to the false year again is what the owner's rule on servers is for.
* **A clock set too low by a person's typing error** (E6), ten years say, makes every true ctime false: the scan replaces them, and they are gone. Files not touched since keep their mtimes, so builds of them stay right; a backup that goes by ctime takes everything again. So the scan waits until `BACK` has stood for an hour of running time in this mount before it replaces the first one, and **before each batch of replacements it moves the mark to the clock by rule 2**, in the batch's own commit (G4: the bit judges by the mark, and on a disk where nothing is changed after the correction the mark would still be the wrong one). By the right mark the true dates are no longer false.
  `BACK` stays and goes on. What the hour costs when the clock is put right in it: a file written meanwhile has a ctime AND an mtime ten years low, and keeps them. **A source edited in that time looks older than what was built from it, and a build misses the edit**: that is said on the SCREEN at the moment the clock is put RIGHT, not when it was set wrong: "The clock was wrong until now. 3 files were saved with a wrong date. Save them again before you build." The files are known in that mount: their ctime lies between the low mark and the mark before the correction. Their names go to the log. It is a notice where the disk-full notice stands, and it stays until it is closed.
  A build that runs with nobody there is not helped by it. A restart begins the hour anew; a machine that never runs an hour keeps `BACK`, which harms no order. Only the replacing waits: reading, sealing and
  the end of `OWED` go on meanwhile. The change of mark and what it will do is said at once.
* mtimes stay: they are a program's. So the message says: "delete what was built in the wrong time". Rule 1 gives the same message; it does not ask, because its clock was set by a person or is trusted, and the same person can be asked only where one is.
* No epoch number is needed: "this volume went back" is that bit, and it is cleared when nothing is left that says otherwise. The second place where one was missed (a set mtime taken for the mark) is closed by asking ctimes only.
* It needs a clock that gives a time; a battery clock is one, since the person says it is right. With a change of someone else open or staged it answers "busy". It works while `OWED` stands too: `BACK` makes the scan pass over the false ones.
* **A time server.** The owner decides (`OWED.md`), nothing of it is built. The rule put to them: there is ONE trusted time, given by a person or by a battery clock, or by an answer that fits it. An answer is compared with the trusted time only, never with a clock that an earlier answer moved (D2). One that lies less than 86,400 s from it is taken, and is `sure`.
  Another one moves nothing that a file system reads: it is kept beside the clock until a person has said which is right. With no trusted time (no battery), an answer is taken if it is not before the mark of the volume the system runs from; other disks and sticks have no vote; it is not `sure`. Not caught: a first answer too far ahead there, and a person's own typing error.
  The 86,400 s here, in the scan and in rule 1 are one constant.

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
| Bit and mark not together? | Section 4's table; with the bit clear and a whole mark the volume is open to old builds (below, "Can a system") |
| Which commit is the first with a mark? | The first of the new build, whatever it changes |
| A mount that writes nothing (`mount_view`, a read-only volume)? | No scan, no line about times. Seals are checked, a mended bit is mended in RAM |
| A file without room at the last time? | There are no round-ups, so nothing special |
| A block without a seal in a v7 volume? | Section 2, rules 1 to 3 |
| "The largest row"? | Greatest gain, then the smaller key. The old block of a row set again is released in that commit |
| An inode over the bound with nothing to move? | Section 5: refused only when the change makes it larger |
| Several commits in one change (grow, migration)? | Each writes mark and bit |
| Is a volume with a mended block clean? | No |
| The scan seals an inode: its times? | As they were, but for a false ctime while `BACK` stands (section 8) |
| Is an unsealed inode staged with the last commit of the scan? | Not possible: every inode the new build writes has its seal, or its parts end past 4056 |

| build | a volume of the new build | what it does to it |
| :--- | :--- | :--- |
| before SR154 | reads, whole seconds | writes, and unlocks it: adopted anew next time |
| SR154 to today | whole seconds, rows apart as ever; read-only from the first given mode on | until then: writes, drops seals and mark, adopted anew next time; its `--repair` drops ALL seals, and any modes with them |
| exec-join with SR10912 only | calls every inode with a seal damaged; read-only only once the bit is set | nothing, but refuses what has no row: needs SR10913 |
| the new one | | |

**Can a system installed today go on writing?** Longer than version 3 said, not for ever. What an old build does to a sealed inode is not to misread it: it writes it without the seal, and the slot without the mark. Lost are nanoseconds, the order of the next few minutes, and the MODE. The first two are what such a system gives anyway, and `OWED` mends them. A lost mode makes a 0444 file writable, unseen.
So bit 33 is set as soon as a GIVEN MODE is on the volume (section 4), not by the first commit. Until then the volume is written with seals and mark and the bit clear; an old build writes on it, its slot has no mark, and the next start of the new build finds `OWED` as after any such visit. `chmod`, and every file a Linux program makes, gives a mode: a machine that builds programs shuts its volume in the first minutes; a home volume on
which only native programs save stays open.
A program that comes in an archive with `una:mode` gives a mode too. A visit costs: whole seconds for what was written, and one more scan.
*Three conditions.* Before a build with SR10912 is installed anywhere it must know (a) the magic at 4056: else it calls every sealed inode damaged and refuses to write it; (b) the piece of length 0 that ends a row stored apart, section 5: else it calls the row damaged, holds the repair, and `--accept` drops the row (E3). **This is a condition for SHIPPING and no rule of the program**, for no build can know which others are installed: the new build is not given out before every build with SR10912 that was given out knows (a) and (b).
(c) Going back by starting the old system works only until that first mode: the screen says it once, before: "From now on older versions of UnaOS can read this disk, but not write on it."

**OPTION, not decided and not built: "keep this disk writable for older systems".** The line above tells, it does not ask, and a program can give the first mode with nobody at the screen.
1. One switch for each volume: the row `una:older-may-write` on its top folder, an `Int` (1 = on, 0 = off). There is no Bool, and a new type there would make the top folder unreadable to every build of today (RUN by the reader). Only who may set the clock may change it.
2. On: `chmod` answers as on v3 to v6, `open(O_CREAT)` and `mkdir` store no mode, an archive's `una:mode` is left out and counted. `stat` shows today's guess. Bit 33 stays clear.
3. Off: as this text has it everywhere else.
4. It can be turned on only when the volume holds no mode, which is exactly `OWED` clear and bit 33 clear: `OWED` is not cleared before a found mode has set the bit (section 4), and a mode stored meanwhile sets it in its own commit. No new state. While `OWED` stands: "Not yet: 12,000 of 100,000 files of this disk have been read."
5. **Bit 33 set means off, always**, whatever the row says and also when the last file with a mode is gone. With the bit clear, no row, a row that cannot be read or a top folder made anew counts as ON. Before the scan has ended it is ON too, but a mode that is already on an inode is kept, and sets the bit when it is found.
   What follows, plainly: **no volume that exists today has the row, so after the update every one of them keeps NO file permissions that programs set, until a person turns the switch off.** The other choice (no row = off) shuts every such disk to older systems at the first program that sets one. The owner decides.
6. A volume formatted by the new tools has the row at 0.
7. Turned off by a person: "Older versions of UnaOS will no longer be able to write on this disk once a program sets file permissions. This cannot be undone." *Turn off* / *Keep*.
8. At EVERY start at which it is on for want of a row (so a row lost later is never silent), and once when a person has turned it on: "Older versions of UnaOS can still write on this disk. File permissions set by programs are not kept until you turn this off." Turning it on when a mode is there is refused: "Files on this disk already have permissions that an older version would lose."
9. Price while on: a build that sets 0755 gets the guess (section 6), and a 0444 file is writable for its owner. Seals, nanoseconds and the mark stay until an older system writes. An older build keeps the row (RUN by the reader as an `Int`: through changes, a repair, growing). The installer copies the volume sector by sector (READ, `install/unafsmirror.rs`, `clone_span`), so the new disk has the row, the bit and the modes of the old one.
10. Test: with it on, no path stores a mode and the bit stays clear through a build, a repair and a scan; the row lost, the top folder made anew, and a visit that cleared the bit over modes.

## 11. The findings, one by one

| # | accepted? | the rule now |
| :--- | :--- | :--- |
| A1, B1 brought back, sent forward again | yes | no scan, repair or slot works out a mark; the mark in its commit is the record (3, 8). No epoch |
| A2 one bad ctime becomes the mark | yes | ctimes are read only by the scan, with a bound; ctime cannot be set (4, 7) |
| A3 the rebuild from the other slot | yes | there is no rebuild (3) |
| A4 a half scan made final | yes | `OWED` stands on the disk until the scan has ended (4) |
| A5 the end refuses too much | yes | nothing is refused; pinned (7). Day-back is asked first |
| A6 65 of 224 flips unseen | yes | one check, fixed place, the magic under it (2) |
| A7, B2 damaged seconds or mode sealed as good | yes | a damaged inode is not read, so not written back (2) |
| A8 bit and mark part | yes | every commit writes the mark; what the bit says beside it is in section 4's table |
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

* Each of 32,768 bits of an inode block, in five shapes and in inode 4: contents, times, mode, rows and pieces come back right; `fsck` says `mended`; two flips: refused, never another value. An administrator deletes it, then repair: clean; a save over it: refused.
* Each of the 960 bits of a slot; the slot cut at every byte by a write that errs: the old or the new commit, `Doubt` agrees with the next mount, and the mark is that commit's.
* No clock, or its lock held, with and without a mark, in the middle of the scan; a change given up while a server's date is wrong.
* A volume brought back by the clock and by the command; then `fsck --repair`, a remount, a torn next commit: new files keep the clock's date each time.
* Adoption: cut after every commit of it; a sealed 0444 file saved in the middle of it keeps seal and mode; the log writing meanwhile; ctimes in 2099, 9999 and `u64::MAX`, with a sure clock, an unsure one and none; the bit stripped by hand.
* A mark at the last time: delete, reclaim at mount, snapshot drop and repair work; no program reads a negative time.
* `layout` at 2,975, 2,976 and 2,977 bytes; the reader's record of 23 rows moves 3; 41 grants: take one back, save, rename; the charge equals what is written.
* Each of the 4,096 modes; each of the six verbs on a 0444 file by a native person, a Linux program and the kernel; a native save keeps 0755; an archive there and back.
* The last sector, and the last 40 bytes, of every shape of inode zeroed: with `ALLSEALED` damaged, never old; an over-full one is still old.
* A damaged file, folder and inodes 1 to 4: who may delete, what the folder made anew holds, and that no private file becomes readable.
* A snapshot of old-form inodes on an `ALLSEALED` volume: restore, drop, repair. One from before and one from after `ALLSEALED`, the last sector of a sealed 0444 file zeroed in each: the first is said, the second refused.
* Modes on a volume whose bit was taken off by hand: a mount, a scan and a repair each set it again; every seal is still there after the repair.
* A slot with the bit clear, cut at every byte over a new slot and over an older build's: `Doubt::look` and the next mount agree.
* `BACK` with `OWED`, a ctime every six hours for ten days ahead: the mark does not move. A file of 2099 in the folder of the change, clock right: the change has the clock's time.
* Volumes with the bit under a build that does not know it: reads, refuses, not one byte changed; the owner walk answers as before.

## 13. The third read, one by one

| # | the rule now |
| :--- | :--- |
| C1 a repair frees live blocks; "damaged" without a seal | in code, SR10912; the three rules are in section 2 |
| C2 snapshots | old form for good; damaged ones named, dropped or forgotten (2). The first two in code |
| C3 before adoption | there is no such time: a mark from the first commit, `OWED` on the disk (4) |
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

## 14. The fourth read and the second look, one by one

| # | the rule now |
| :--- | :--- |
| D1 a volume brought back goes forward again | `BACK`, in the commit that moves the mark (8). Not built before it is read |
| D2 the server's second answer is believed | one trusted time (8, `OWED.md`). Not built before the owner has answered |
| D3 a folder that reads empty is clean | in code: a list ends where its size ends; an inode its folder does not name (2). Also the list of snapshots and the queue |
| D4 `utimensat` far ahead | in code |
| D5 a row's check is damage | excepted (2), and built with the check (5) |
| D6 ways out that do not open | in code: the table in section 2 |
| D7 an older block of the same inode | said, accepted (2) |
| D8 `OWED` need not end | the reading ends whatever the room (4) |
| D9 a dropped seal takes the mode | refused with ENOSPC (5) |
| D10 left over | A2, A4, A8 and line 97 put right; the first commit no longer shuts the volume (10) |
| Sequence 8, a build while a volume that went back is scanned | closed by `BACK`: every change has the clock's time |
| Sequence 9, `utimensat` far ahead | closed, in code |

## 15. The fifth read, one by one

| # | the rule now |
| :--- | :--- |
| E1 modes with the lock off | the bit follows the modes that ARE on the volume; `OWED` waits for it (4). **Left:** between a visit from before SR154 and the first pass of the scan |
| E2 a broken mark passes for an older build's slot | zeros, but for one bit, or `UNAFSHS1` are its sign; anything else is not valid (3). The price in section 4 is gone |
| E3 older builds and the row's check | the second of three conditions (10) |
| E4 `BACK` with `OWED` climbs | the scan raises no mark while `BACK` stands (4) |
| E5 the floor believes a false date | one function for both (4, 7) |
| E6 a clock ten years too low | said, and the scan waits an hour (8) |
| E7 two kinds of stray bytes are read | *torn*, not clean, written whole by the repair (2; in code) |
| E8 a hold without an act | `found-<n>-2` (2; in code) |
| A sealed file only a snapshot holds, last sector lost | the mark says since when all is sealed (2, 3); accepted for older snapshots |
| The lock is told, not asked | an option (10), for the owner |
| Sequence 2, now once for each visit | **accepted**, said at the start of the scan |
| Sequence 10, an old visit with a clock far ahead, then a right one | closed by E5 for the file, its folder and the root folder |

## 16. The sixth read, one by one

| # | the rule now |
| :--- | :--- |
| G1 one bit in an old slot's zeros costs a commit | one bit passes as zero (3) |
| G2 *torn* fits every inode with fine times | a whole `UNAFSNS1` trailer is known and passed over (2) |
| G3, G5 the switch | an `Int`; lost = on; on only after a finished scan without a mode; words for the person (10). An option |
| G4 the hour | the mark goes to the clock before each batch of replacements; a source edited in that hour must be saved again, and that is said (8) |
| G6 a condition that is no rule | a condition for shipping (10) |
| The window after a visit from before SR154 | open; a repair by today's code drops all modes, and the mount's line says that permissions may be gone (4) |
| Said to be in code and was not | *torn* and `found-<n>-2`: in code since 0e28f524b. The row's check piece and sealed holes: marked "not yet" (2) |

## 17. The seventh read, one by one

| its finding | the rule now |
| :--- | :--- |
| 1 a year put right after the first batch | the mark goes to the clock before EACH batch (8) |
| 2 the switch | bit set = off, always; the line at every start for want of a row; ON until the scan has ended; "no mode" = `OWED` clear and bit 33 clear; what it means for every disk of today is said (10). An option, for the owner |
| 3 a flip in the old mark's own magic; "never answered as landed" | said; struck (3) |
| 4 the marks "in code" | true since 0e28f524b, and for the length word and the values since the commit that brings this version |
| 5 "save again": said where | on the screen when the clock is put right, with the number of files (8) |
| the times trailer's other words | torn, not damaged (2; in code) |

**Everything a person reads, in one place** (proposed words; none is built but the fsck lines of the host tool):

| when | words |
| :--- | :--- |
| the clock is put right after a wrong setting | "The clock was wrong until now. 3 files were saved with a wrong date. Save them again before you build." |
| the time goes back by a day or more | "Files made in the wrong time will look newer than new ones. Delete what was built in that time." |
| an older system has written | "An older system has written on this disk. File permissions may be gone." |
| the scan runs | "File times of this disk are being read. Until then a build can miss an edit if the clock is behind." |
| before the first permission is stored, switch off | "From now on older versions of UnaOS can read this disk, but not write on it." |
| the switch is on for want of a choice | "Older versions of UnaOS can still write on this disk. File permissions set by programs are not kept until you turn this off." |
| turning the switch off | "Older versions of UnaOS will no longer be able to write on this disk once a program sets file permissions. This cannot be undone." |
| turning it on too early, too late | "Not yet: 12,000 of 100,000 files of this disk have been read." / "Files on this disk already have permissions that an older version would lose." |
| a damaged file | "This file is damaged; an administrator can take it away." |

## 18. The eighth read, one by one

**An entry's number is not believed.** One rule, in the crate: before any act through an entry (lookup, delete, remove a folder, rename, save over, `--forget`) its number is asked against the inode. It is wrong when

* the number is 1 to 4 or the folder's own; or
* the kind the entry gives is not the inode's (acts only; the check calls that damage of the inode); or
* the inode says another folder or name (volume version 6 on) **and is named there**, or the folder has a second entry of this name. When it is not named there, its own words are the damaged ones: the act goes on, and `--repair` writes the place again. So a flipped bit in a file's own name or folder costs no save. (The small guard in the first-boot kernel, `join-0d-entryguard-b.patch`, asks less: number and folder alone.)

A wrong entry is refused as damage and nothing changes. For the check: such entries are *names that lead astray*, not clean, and they hold no block, for no count hangs on a name. `--repair` takes the entry away and the inode that says this place gets its name back, with no word from a person. `--forget <path>` takes the name only, never the inode.

| what stands there | the check | who mends it |
| :--- | :--- | :--- |
| an entry to 1 to 4, to its own folder, or to an inode named elsewhere | names that lead astray | `--repair` |
| versions 3 to 5: two names of one inode (nothing says which is right), and the file whose name was changed, now without one | one name too many; files with no name | a person: `--forget` one of the two, the name alone goes; `--repair` gives the other file the name `found-<n>` |
| two like names in one folder | one name too many | `--repair` renames the later one `found-<n>` |
| the same inside a snapshot | a damaged inode in a snapshot; holds nothing | goes with the snapshot |

| its finding | the rule now |
| :--- | :--- |
| 2 the number | above; in code |
| a folder whose size reads 0 | with pieces: damaged, for the listing, the lookup and every act; in code. With its pieces gone as well, the live system cannot tell it from an empty folder without reading every inode: a removal of it goes through, and the check then finds its files without a name and `--repair` names them |
| the lookup in a damaged folder | kept: a name in the readable part is found, so that the file can be copied out. The file found is as writable as its own rows say; the folder's list is not changed by any act while the listing refuses it |
| 4 a flip in the times trailer costs the contents | costs the times: torn, read, put right by `--repair` (2; in code) |
| 5.1 `found-<n>` twice | one place gives such names, for every road; in code |
| 5.2 a torn inode a snapshot shares | the volume stays not clean until the snapshot goes, and says the act: drop the snapshot, or `--forget-snapshot <n>`; in code. Not called clean, for nobody rewrites a snapshot and the damaged block would be read for as long as it lives |
| writes into a folder's own contents by number | refused (`IsADirectory`); in code |

**A queue that waits is no damage** (the other seat's probe, 0e28f524b). The power goes inside the deletion of a snapshot: its blocks stay on the reclaim queue with one reference each, and the next mount gives them back. The check did not know the queue: it called this sound volume unclean, a repair gave the blocks back, and the next mount gave them back again, under live files. The walk now counts the queue's references: clean, with the number that waits said beside it, and a repair leaves both alone. In code.

## 19. The other seat's third report (advtime, REPORT-3), line by line

Its figures are of c14c138ce and ad223a026. "Cured at" = the commit that has the cure. "Open" = the fault is in the code today. Where this says how it was seen: *probe* = a host test in this branch, *read* = by reading the code only.

| part 1: times | state | |
| :--- | :--- | :--- |
| the floor is closed only for the file written: a sibling written later is missed (F2) | **open** | read. Only on a volume without a mark and with no reading of the clock. The rule is written (4), not built |
| one more mount brings the old date back (F2) | **open** | the same rule (4) |
| a clock a little behind is missed on a volume without a mark (F3) | **open** | probe a04, left out as red; the same rule (4) |
| `touch` does not use the cure (F7) | **not ours** | `linuxabi/meta.rs:106`, SR11061, the self-hosting builder after the merge; the crate's `stamp_of` is there since 6efe1fb62 |
| a program's own time can become the volume's mark (F6) | cured at 2bc31e769 | probe e17: only the change time is asked, which no program gives |
| a name with a NUL stopped changes and repair (F4) | cured at 0d178cc0f | no such name is made |
| one bit in unused bytes stopped changes and repair (F4) | cured at 9edb7a51c | probe; the next write lays it over |
| a healthy file with a hole could block repair for good (F5) | the block stays, "for good" cured at 0d178cc0f | read. A hole and a lost piece look alike while a block has no owner. `--accept <file>` ends it, in the host tool |
| FAT: a refused time write still answers success | **open, as chosen** (SR10914) | the file has the size that was asked for; the refusal is logged. A build tool then misses that edit |
| a08: 5 of 10 changed texts pass its source check (F10) | **open** | the test runs the kernel's own function; the check of the text around it is as the report found it |

| part 2: damage and repair | state | |
| :--- | :--- | :--- |
| 1 one bit makes a folder read as empty (A0) | cured at 50e406bff; "size reads 0" at 91dabb974 | probes. Left: size 0 and no pieces as well, which only the check sees (18) |
| 2 the snapshot index: repair frees what only the snapshots held (A1) | cured at 50e406bff | probe |
| 3 a lost piece written over: repair says clean, 4,092 bytes stay zero (A2) | **open** | read. A write into a hole of a file is legal, and the live system does not know that a block without an owner exists. The check before the write says it |
| 4 the root: 409 of 32,768 flips refuse every create (A3) | the refusal stays; a way out since 50e406bff, in the host tool alone | read for the 409. `--accept` makes a folder that does not read anew under its number and its files come back. **Open: no kernel file calls it** (8) |
| 5 repair stamps a damaged name over the good one (A4) | **open** | read. The list and the inode disagree and neither has a checksum. Since 91dabb974 the wrong one is known when the damaged name is another file's too; else the list wins, as before. The name index is a third copy and could decide |
| 6 one bit in the reclaim queue frees live blocks at the mount (A5, k04) | cured at the commit that brings section 20 | probe |
| 6 one bit in a snapshot's inode, then the snapshot is dropped (A5, w6) | cured there for the host tool; **open in the kernel** | probe; section 20 |
| a waiting queue is called unclean, and a repair frees its blocks twice (0e28f524b) | cured at 91dabb974 | probe, versions 3 to 7 |

## 20. The look before a drain (QUEUECHECK)

| | |
| :--- | :--- |
| what was | a mount gave back whatever the waiting queue named. One flipped bit in it, 161 of 600, cost a live file its block, with no repair involved |
| the rule | a queue is drained only if every block of it that the live tree or a kept snapshot has too is counted for all of them, and every record was read whole. Else it stays: one log line, no error |
| ran | 600 flips of the queue: 201 held back, none lost a live block. 114 of the held ones were tried further: `--accept` of the file the check names, the next mount drains, all clean. 10 flips of a pointer in a snapshot's inode, then the drop: 2 held back, none lost |
| "work left, held back", never "not clean"? | so where the kernel had no time to look, or the block is sound and somebody else's record is damaged. **Not where the queue's own number is wrong**: then a file and the queue name one block counted once, and nothing on the disk says which of the two pointers is the flipped one. If it is the file's, its true contents are the blocks that look free. A repair that decided this by itself would free live data half the time. So the check names the file and a person decides |
| what the look reads | the images of the 4 GiB card, opened read only on the host: 2,384 files 3,058 reads; 5,690 files 7,277; 19,432 files 25,157 (a mount without a queue: 14, 21, 53). Time there 19, 45 and 116 ms, out of the host's cache. **On a real disk not measured**; at 0.1 ms a read it would be 0.3 s, 0.7 s and 2.5 s |
| when | only when a queue waits: after a power cut inside the deletion of a snapshot, or while one is held back (then at every mount) |
| under what, in the kernel | read. `prebind` mounts before it takes the `MOUNT` lock, with interrupts open, holding the commit ticket (x86) or the bind latch; a caller with a small stack waits for the task `unafs-bind`, at most 1.5 s. The look ends after 1 s. **Whoever asks first for the volume waits that long**, a drawing task too. Under the lock or masked it is not made and the queue waits; at boot before there is a task it is made |
| what that leaves | a volume too large for 1 s is never drained by the kernel. The blocks stay in use, nothing is lost, and `unafs fsck --repair` on the host drains when it mounts. To mend it: a worker that looks in pieces and starts again when the volume changed. **A row, not built** |
| the drop in the kernel | `snap drop` runs under the volume lock, masked. It walks the dropped snapshot there already (2,999, 7,126, 23,804 reads on the same images); the look is as much again, and once more for every other snapshot kept. Not made there. The same worker would do it: the drop only queues, the worker looks and drains. **A row, not built** |
