NOT CLOSED

# File times finer than a second, third read: the cures of my second report

Read: `exec-finetimes` at c14c138ce, in a scratch tree of its own. Nothing of theirs was changed, nothing was booted. Not opened:
`docs/dev/evidence/finetimes/`, the ledgers, commit messages, and every source file outside the three allowed paths.

**RUN** = a host test. **READ** = by reading only. **PAPER** = reasoned, not shown. Every probe was run at c14c138ce ("now") and, where it
builds there, at 654f6ff8f ("before"). T is the probe's zero second. "The mark" is the volume's highest given time. "No reading" is a clock
lock that is held, or a clock nobody set. "Missed" is an edit whose new time is not later than the output built from the file.
Line numbers are of c14c138ce; `fs.rs`, `inode.rs` and `fsck.rs` are the crate's (`unaos/libs/fs/unafs/src/`).

In short:
* **The mark after a given-up change is closed** on every road I found the kernel to have.
* **The floor is closed only for the file that is written**, not for the volume.
* **Repair still frees blocks in use.** The road is shut for the live tree's inode records. It is open for snapshots.
* **The repair cure made a new fault:** a volume with no damage, or with one flipped bit in an unused byte, can no longer be changed or repaired.

Probes: `adv3_probe.rs.txt` (times), `sweep_probe.rs.txt` (one flipped bit), `cases_probe.rs.txt` (k01 to k09), `lift_fat_py.txt` with
`fat_probe.rs.txt` (FAT), `hookcheck_probe.rs.txt`. What they printed is in the `*_probe_run.txt` file beside each; FAT and hook check share one.

## 1. My earlier probes, run again (RUN)

| fault | probe | now | where |
| --- | --- | --- | --- |
| the cut of a no-room file goes back below the source | a01 | CLOSED | |
| truncate to the same size keeps the old time | a02 | CLOSED | |
| the wrong date comes back after a correction | a05, a06 | CLOSED | |
| an attribute raises mtime | a10 | CLOSED | |
| "now" on a no-room file | b05 | CLOSED | |
| the kernel's hook loses order without a clock | hook_probe | CLOSED, on the kernel's own text | `unafstime.rs:31` |
| the same, on the old copy of the hook | a08 | still red; it must be, the copy is the old hook | |
| the fallback looks at the wrong file | a04 | CHANGED: one leg of five closed. The others are open when the volume has no mark and the clock reads 1 s behind | `fs.rs:2219` |
| a held lock on a volume without a mark dates a file 2026-01-01 | e08 | CLOSED for that file, OPEN for the volume (F2) | `fs.rs:2219` |
| the mark is lost after a given-up change | e12 | CLOSED (F9 names a rest) | `fs.rs:2181` |
| one bad ns shuts the file and stops the checker | b03 | CHANGED: the checker now goes on and says doubt; the file stays unreadable and cannot be deleted | |
| a million changes hide the round-ups | e11 | OPEN | |
| past the cap, or after a restart, "now" is not raised | e02 | OPEN | |
| a save by rename pays the price of the attribute cure | e03a, e03b | OPEN | |
| no-room files in one second: 19 of 20 edits missed | e10 | OPEN (they say so: order among them is lost) | |
| an older build drops the ns; a wild reading; a lost or hostile mark; a failing slot write; a program's time near now | a03, a09, b01, b02, b04, a11, e09 | OPEN, as before; seven of their ignored reds cover most of these | |
| room gone after 38 pieces | b06 | as before | |
| FAT: truncate to the same size keeps the time | F6 | CLOSED (RUN, section 5) | `fat.rs:8163` |

a07, a12, b07, c01, c02, d01, h01, h02, h03, h10, h20: held before, hold now.

## 2. Findings, worst first

### F1. One flipped bit still makes repair free blocks in use, then say "clean" (RUN)
285,030 single flips on a small volume were tried (each bit of each byte that is not zero or follows one that is not, and a 67th of the rest; the
tree nodes with a checksum and file contents thinned), each on a fresh copy, each followed by a dry check and a repair.
**No flip in an inode record of the live tree makes repair free anything**: that part of (c) holds. 36 flips elsewhere do:

| record | what the flip does | result |
| --- | --- | --- |
| contents of the snapshot index | the count falls, a snapshot is not listed | every block only that snapshot held is freed, then "clean" |
| inode of the snapshot index | the same | the same |
| a snapshot's inode block or map leaf | an inode looks like another, or like none | its blocks are freed, then "clean" |

* k03: a snapshot that alone held 1,000 blocks, one bit in the index: repair gives back 1,005, the snapshots listed are 0, and the next check is
  clean. The same before.
* k05: the block of one snapshot inode is all zeros, as after a write that never arrived: 1,000 blocks freed, then clean. The same before.
* Why: `snapshot_reach_seen` (`fs.rs:5866`) asks only `inode.unread`. It never asks whether the inode has the id of its map slot, and a zero
  block decodes as an empty inode with nothing after it, so `unread` is false. The catalog's trees are counted by `inode.id ==
  CATALOG_INODE_ID`, so one bit in that id loses all of them. The index's contents have no checksum, and `fsck.rs:474` believes a short list.
* Missing check: id equal to the slot, a zero block at a slot in use is damage, and a snapshot index whose bytes do not end where its count
  says is doubt.
* No flip made repair loop or panic.

### F2. The floor looks at one file, not at the volume; the next edit is still missed (RUN)
`look_first` (`fs.rs:2219`) asks the file, its parent folder and the root. A sibling written later is not seen, since a write changes no folder.
* f01: `out` has T+200, then `src` in the same folder is edited with no reading: T+0.000000014. Missed. Before: 2026-01-01.
* f02: after one more mount the volume has a mark again, a low one, and the look is not made at all. A file of T+500 is edited and goes to T+100.
* Holds: two volumes with different newest times (f06), a volume mounted before the clock is set (f06), and 1,296 writes on a volume with a mark
  over steps of 0, one tick, 1 s, 3 hours, a held lock and no clock, in all orders of three (f08).
* State needed: no mark (one commit by an older build, or a bad checksum) and no reading at the first change.
* Missing check: take the floor over all inodes once, at the mount of a volume without a mark. The inode map is walked for less.

### F3. With no mark, a clock that READS a little behind is not caught (RUN, as before)
f05: the output has T+100000; the edit after it gets the same time for a step back of zero, T+99999.999999999 for one tick, T+99999 for 1 s and
T+89200 for three hours. `look_first` returns at once when there is a reading. With a mark all four hold.

### F4. NEW, by the repair cure: a volume without any damage can no longer be changed or repaired (RUN)
`owner_lost` (`inode.rs:226`) calls a record "unread" when any byte 24 or more after its last part is not zero, or when the name goes on after a NUL.
`write_inode` (`fs.rs:3367`) then refuses, and repair writes nothing while one such record exists. Three ways in, all three fine before:
* **k02, no damage at all.** The crate accepts a name with a NUL in it. That file is created, then every write and rename says "damaged inode
  record", and repair is refused for the whole volume. I found no check against a NUL in `vfs.rs` or the kernel's `unafs.rs`; whether
  a program can get one there I could not follow (outside my paths). A Linux path cannot carry one.
* **k06, one bit in the unused tail of a record.** Before, harmless. Now, in the root folder's record: no create, no delete. In the attribute
  index's: no create, no attribute, no delete. In the snapshot index's: no snapshot. Repair writes nothing, so it stays so.
* **k09, the same bit in a folder's record.** The files in it cannot be deleted and the folder cannot be removed; both could before.
* PAPER: a later build that adds one more part at the end of the record, as the ns part was added, makes every such record "unread" here. Their own
  rule for growth, that an older reader stops at the part it knows, no longer holds for this build or later ones. The length word covers only a longer times part.
* Missing: a way out. Zeros behind the record can be restored when every named block is accounted for and nobody else claims it.

### F5. NEW, by the repair cure: their own way out leaves repair refused for good (RUN)
A hole is legal, but `short_of` (`fsck.rs:179`) takes a hole with an ownerless block right behind the piece before it for a lost piece.
k01: a damaged file is deleted, as `release_inode` (`fs.rs:5289`) intends. Its blocks stay counted "until a repair shows that nobody owns
them". A healthy sparse file lies beside them. Repair says damage in the healthy file and frees nothing, and says so again each time. Before:
clean. The healthy file reads whole throughout.

### F6. NEW: a time a program gave becomes the volume's mark (RUN)
Against their rule that a program's time does not feed the mark. `look_first` takes the highest mtime the file or a folder shows, and mtime is
where `touch -d` writes. f03: a file given 2099 by a program, no mark, no reading at the first change: each later file is dated 2099 while the clock is one
nobody set. With a clock that was set the volume comes back at the next reading. Before: held. Missing check: use ctime only; no program sets it.

### F7. `touch` does not use the cure (RUN for the crate, READ for the call)
`linuxabi/meta.rs:106` calls `fs.stamp()`, which has no file to look at. `stamp_of(id)` (`fs.rs:2212`) was made for that, and nothing in the paths
I may open calls it. f04: a file of T+100 is touched with no mark and no reading: T+0.000000011. By reading, asking it at `meta.rs:106` closes this.

### F8. "Clean" is said over a loss (RUN, as before)
The contents of folders have no checksum. k08: one bit in the count of a folder of 5 files: it lists 1, repair says clean and gives back
nothing. In the sweep a name vanished from a folder and "clean" followed for the root, the small and the large folder. The four other files are whole
and still have their inodes: `parent_link_faults` (`fsck.rs:530`) walks from names to inodes only. Missing check: an inode with a parent that no
folder names.
* k04, one bit in the queue of blocks to be freed: of 3,584 flips, 123 refuse the mount and **181 let the mount's own drain free a live file's blocks,
  and a new file is written over them**. This is not repair, and it happens by itself. The same before.

### F9. The mark after a given-up change: closed, with a rest only the crate can reach (RUN)
Points where a change can be given up, from the code: a refusal before anything is staged; an error in the middle, unwound; a failed write of a data
block, of a root record, of a flush, of the flip; a second stage that takes the place of a lost one; a reload; a new mount.
* g01: 9 operations, stopped at every device call, then going on, reloading or mounting: 576 points. Then the next change, then a remount. Lost
  marks: **0 now, 274 before**.
* g02: inside a batch with something staged, a change that took a time and is then refused before staging leaves its low mark, and the commit
  lands it: an attribute with a name of 5,000 bytes, or a lone `stamp()`. Missed by 1 s. Five other refusals take no time.
* g03: a lone `stamp()` followed by `commit()` lands the low mark.
* READ: the kernel's batch road throws the whole mount away on an error, so I found no road of the kernel to g02 or g03.

### F10. Their new a08 tests the right function; the source check beside it lets the line move (RUN)
The test runs the real `of_look`. The anchor and the lock are still a model. I ran their check against ten changed texts of `unafstime.rs`:

| change | their check |
| --- | --- |
| a remembered time in the last line, in a `static`, or by a second `return` | red |
| a battery's clock counted as set; another reader of the clock | red |
| another function installed, the old text left in a comment | passes |
| a second hook set right after the first | passes |
| a second `kernel_now` for the other processor | passes |
| the test switch's `return` made unconditional, giving a remembered time | passes |
| `LOOKS` = 0, so that every reading is a miss | passes |

Not covered either: `clock::unix_fine_within` giving a remembered time by itself. Cheap: count `set_fine_clock_hook(` = 1 and `fn kernel_now` = 1 outside comments, and pin the `return` line too.

### F11. Places that still see seconds only (READ)
The three named paths compare the full time: `apptrust.rs:153`, `appres.rs:352` (both by `vfs.rs:120`), `attrfacts.rs:134, 219, 235`. The rest, at c14c138ce:

| place | time | compared or shown |
| --- | --- | --- |
| `vfs.rs:5900` and `:2280` (state of an open file), `openobj.rs:315` | seconds | handed out |
| `vfs.rs:2204` (a listing's entries) | seconds | handed out |
| `attrsys.rs:299-305` (the native programs' stat) | seconds | handed out: a native program that compares times misses an edit in the same second |
| `attrfacts.rs:284` (`una:facts-mtime`) | seconds, the ns beside it in another row | a program that reads only this row compares seconds |
| `unafs.rs:7961, 7997` (a file's versions) | seconds | handed out |
| `geodew.rs:170, 285` (export and import) | seconds | the ns is dropped on the way |
| `unafstime.rs:156-173` (boot witness, `m1 > m0`) | seconds | compared, in a test only |
| `linuxabi/meta.rs:45` (a file not on UnaFS), FAT `vfs.rs:1583-1620` | seconds, or 2 s | the medium has no more |

I found no caller left in the allowed paths that DECIDES by seconds alone. The callers of the native stat and of `media_lines` lie outside them.

## 3. (d) The owner row (RUN in the crate, READ in the kernel)
* `row` and `has_row` (`inode.rs:282-292`) say doubt for a record not read whole and for a row stored apart. They are asked at `unafs.rs:1550-1558,
  7169, 7255, 7469, 7493, 7520, 8586` and `sysleaf.rs:36`.
* k07: every bit of the record of a file owned by alice was flipped; 32,317 records still read. In 46 the owner is gone and `has_row` says **"surely
  none"**, not doubt: the row is still there under a name one letter off. As before. No checksum, so the crate cannot know.
* One place still reads doubt as "no owner": `vfs.rs:5751-5756` (`native_own_row`), used at 2310, 2348, 2404, 2473, 2549 and 2647. By reading, unlink and rename ask
  the full check first, which refuses. What is left: a file the kernel makes in a folder whose owner cannot be read gets no owner row.
* `get_attribute` (`fs.rs:5163`) does not ask `unread`; for such a record it can answer "no such row". No single flip in k07 made that differ from
  `has_row`. Its callers for "owner" (`users.rs:3874`, `rootacl.rs:66, 283`, `heldhome.rs:72, 574`, `pathauth.rs:454, 470, 525, 683, 953`) take that for "no owner".
* A row `grants:` stored apart is neither listed nor carried (`unafs.rs:1417, 1564, 7553`, `vfs.rs:2505, 5984, 6014`). It gives nobody a right.

## 4. (c) The kinds of records and what one bit does (RUN)
Full table in `sweep_probe_run.txt`. "Clean over a loss" counts cases where a file, a name or a snapshot was gone or unreadable and the check said clean.

| kind | flips | repair freed blocks in use | clean over a loss |
| --- | --- | --- | --- |
| inode records of the live tree (files, folders, catalog, queue) | 22,797 | 0 | 93 |
| folder contents | 48,317 | 0 | 20 |
| snapshot index, contents and inode | 1,315 | 3 | 24 |
| inodes only a snapshot has | 83,365 | 28 | 78 |
| map leaves and other blocks without a magic word | 58,173 | 5 | 0 |
| tree nodes, map nodes with checksum | 1,773 | 0 | 0 (an error is said) |
| superblock and root records | 1,678 | 0 | 0 |
| large attribute, file contents | 66,240 | 0 | 0; the changed bytes are not noticed (no checksum) |

(The catalog's contents, 1,372, make up the rest: none freed.) In 5 cases in the root folder's record a repair after one more create gave back one block; I did not trace whose it was.

## 5. (e) FAT truncate (RUN, on the kernel's own text over a disk in memory)
`lift_fat.py` cuts the body of the FAT truncate out of `vfs.rs` and 28 functions out of `fat.rs` and `fat/replace.rs`, unchanged. The disk fails at the nth sector
operation, reads included: the write lost or landed, that one failure or all from there on, `Io` or `Busy`. FAT16 and FAT32. Locks, open files and the owner row are stubs.

| truncate | stops tried | size and chain disagree | clusters lost, at most | answers success |
| --- | --- | --- | --- | --- |
| to the same size | 40 | 0 | 0 | 40, in 32 of them the time stays old |
| 3000 to 0 | 90 | 0 | 3 | 0 |
| 0 to 5000 | 180 | 0 | 5 | 0 |
| 3000 to 9000 | 260 | 0 | 1 | 0 |
| 3000 to 3050 | 50 | 0 | 0 | 0 |
| 3000 to 9000, disk full | 70 | 0 | 0 | 0 |

* **Their red, run:** at 654f6ff8f a truncate to the same size leaves the time OLD; at c14c138ce it is new. The red is real and the cure works.
* "Cannot fail halfway" is right for that call: one sector. But it answers success when the disk refused, and only a log line says so. After that a build
  tool misses the edit.
* The other truncates are the same at both commits. An error after the new size is on the disk happens in 54 of 90 stops of "to 0": the file IS empty,
  the program is told it failed, and up to all its clusters are lost. In 40 of all 690 stops the two copies of the FAT differ; no code there notes it for a later check.
* Not run: an error in the owner row (a stub). READ: the row is emptied before the entry is written, so a refused entry leaves the row changed.

## 6. The suite

SUITE

## Not done
Nothing booted. No reading outside the three paths, so callers in `video/`, `clock.rs`, the syscall layer and `pathauth_core` are unread. Two bits flipped at once
were not tried. The FAT lift has no second task running. Repair on volumes of versions 3 to 5 was not tried.
