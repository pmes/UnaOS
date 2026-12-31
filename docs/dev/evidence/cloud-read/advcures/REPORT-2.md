# Second cold read: CURES.md at b5dac8b4f, sections 9, 10 and 11

Read: CURES.md at b5dac8b4f whole; the diff 654f6ff8f..b5dac8b4f of code and format text (the ledger's own diff was not opened); the kernel's owner walk, native create,
save, rename-over, restore, attribute verbs and tree stamping; `linuxabi/dev.rs`, `sys2.rs`; `pathauth_core`. The unafs crate did not change between the two commits, so the
first report's probe still stands for it. `docs/dev/evidence/selfhost/MODE-NEED.md`, which section 11 cites, was not opened (not on the list).

**RUN** = shown against the present crate or the real `pathauth_core`. **MODEL** = a rule of the design, or the kernel's owner walk, written in the probe from its text and run.
**READ** = read in code. **PAPER** = follows from the text. Probe `probe2.rs.txt`, output `probe2-output.txt` (Q1 to Q10). Nothing booted, no source or test changed.

## Answer

Room in every inode is right, and it ends most of what it says it ends. The mode should not be built as written: it sits where the design's own rule for damage forgets it, and the usual native save
goes round it. Section 9, now decided, makes my first finding 1 worse. The sentence on owner rows is not what the code does, but the doubt behind it is justified.

| # | what goes wrong | shown |
| ---: | :--- | :--- |
| 1 | `times back` makes the state that `fsck --repair`, a scan and the slot rebuild each undo | RUN + MODEL |
| 2 | Any one of 448 bits makes a read-only file writable again, and the next write seals that | MODEL |
| 3 | The usual native save passes a read-only file and drops its mode | READ |
| 4 | A file with 31 or more grants is past the bound with nothing that may move: a grant may no longer be taken back | MODEL + RUN |
| 5 | One damaged row stored apart: the file cannot be deleted, nor the row replaced; `fsck` says clean | RUN |
| 6 | One damaged bit takes an owner row away; `fsck` says clean; a home can then be read by all | RUN + MODEL |
| 7 | "The largest first" is read two ways: 3 blocks or 20 | MODEL |
| 8 | Restoring a version is a fifth way to change a read-only file | READ |
| 9 to 14 | smaller, below | |

## Findings

### 1. `times back` makes a state the rest of the design calls damage (section 9 against 4 and 6)
*Design:* the command "makes the clock's time the mark, in a commit of its own. It changes no file." So files keep ctimes above the mark, on purpose. Unchanged in section 6: `mark_low` "when the mark lies below" the highest ctime,
counted against `is_clean`; "`--repair` writes the mark". Unchanged in section 4: a scan takes the highest ctime.
*So:* right after the command the volume is never clean, and the repair sends it back to 2099. A visit of a build before SR154 does the same by the scan.
*Third way, new here:* the rebuild of section 6 step 1 takes the mark of the other slot. Q9: after a volume is brought back, that slot still says 2099 (it is the commit before), so a mark lost next is rebuilt as 2099.
*Also against:* the test "every later time is above every ctime on the volume".
*Worse than before because* the state now comes by a command, for any difference, and the person was asked and said yes.
*Missing rule:* the mark record says "taken back, at this commit"; from then on neither a ctime nor a mark from before it is a witness.

### 2. The mode shares the trailer whose damage means "absent"
*Design, 5:* "a bad check loses the mode with the nanoseconds: the file is 'not given' again. Who may use a file is not touched by that."
*Q7:* a file of mode 0444: each of the 256 bits of the trailer, and each of the 192 bits of the three seconds in the meta trailer (the check covers them): the mode survives in **none of 448**. A flipped bit in the ACCESS time makes a read-only
file writable for native programs. 64 of them (the magic) are not even seen. "Not given" is today's guess, by the first bytes: a data file of mode 0644 that starts with `#!` or `\x7fELF`, and whose name has none of the guess's source-like endings, is shown as 0755 and may be run; a script of 0755 without
them is shown as 0644 and does not; a 0600 key is shown as 0644.
*Then:* "the next write of the inode writes a good trailer", and `--repair` "rewrites those inodes": the loss is made whole, with a good check, and nobody can tell it from a file that never had a mode.
The sentence is true of the owner row and false of the write bit, which section 11 makes a refusal.
*Missing rule:* the mode has its own check (or a copy), a lost mode reads as "in doubt" and refuses a native write until a person sets it, and no repair turns doubt into "not given".

### 3. The usual native save goes round the read-only bit
*Design, 11:* native programs are refused "writing by name, emptying it, replacing its contents and opening it for writing"; a rename "stays allowed"; "a save that replaces the contents (`replace_data`, `replace_fresh`) keeps the old file's mode".
*Code (READ):* the safe save on UnaFS is `put_file_atomic`: write `<path>.new`, then `rename_over` (`fs/vfs.rs:4737` to 4785). By the text that is a rename: it is allowed on a 0444 file, and "a rename over a file brings its own" mode, which for a native
file is "not given". So a native save overwrites a read-only file, AND takes its mode away; a script loses its execute bit by being edited. Only the direct replace (`replace_root`) behaves as section 11 says.
*Missing rule:* a rename-over that is a save (`Keep::Person`, `Keep::Never`) asks the old file's write bit and carries its mode, as it already carries its owner rows.

### 4. Owner and grants never move, so some files can never fit, and rights can get stuck
*Design, 10:* those rows "must never be stored apart"; about 30 grants; "one more is refused"; of inodes that cannot spare the bytes: "only test images can have one".
*Q5:* at most 30 grants of a 64-byte principal beside an owner row under the bound; today's crate takes **41** (record 3,998 bytes), on any installed v6 or v7 volume. I found no cap on grants in the native paths I read. Such a file is over the bound with nothing to move.
*The harm:* "stores attributes apart until it fits. The rule sits in the writer." If the writer refuses what does not fit, every write of that inode is refused, taking one of the 41 grants back included: 40 is still over the bound (Q5: no room found; today it works). A right that cannot be revoked, and a home that cannot be set aside in one
step, since `relabel_move` removes grants one by one (`fs/unafs.rs:7543`). If it accepts instead, the inode may have no room for the trailer once it has many pieces, and "no inode without room" is false.
Also false then: "A rename to 255 bytes in a full record works." With 30 grants it needs 3,220 bytes and nothing can move.
*Missing rule:* a write that makes the record smaller is never refused; state what an inode over the bound may still do; make a cap on grants a rule of its own, said to the person who grants.

### 5. A damaged row stored apart holds the whole file
*Q3, today's crate, one bit of one row stored apart:* reading the row fails; **setting it anew fails, removing it fails, deleting the file fails** ("Invalid Attribute Data"), because each first reads the old value to take it out of the index (`fs.rs:5035`, `attribute_of`; `unlink_facts`).
`fsck` says clean, and the delete still fails after `fsck --repair`. The archive writers stop at such a file too, and with it the backup (`fs/unafs.rs:4414`, READ).
A stored-apart row has no check at all: of 2,496 single flips 390 were refused and **2,106 gave another value, taken as good.** In the inode a flip in a row is as little checked, but it does not lock the file.
Today this can only happen to values over 256 bytes. Section 10 makes it the lot of ordinary short rows, one more block each.
*Missing rule:* a row apart carries a check; an unreadable old value never stops set, remove or delete; `fsck` reads the rows apart.

### 6. The owner row itself
See the part on that sentence below. *Q2:* of the bits of a private file's record, 40 take the owner row away (the five letters of the key), 70 name another owner, 127 change or lose the grant; `fsck` called the volume clean in the three row-gone cases it was asked about. The record of an inode has no check, now or in the design, while the times beside it get one.
*Missing rule:* the check of the new trailer covers the whole inode block, or at least the record. It costs the same 4 bytes, and closes this, my first finding 9 and part of 7.

### 7. "The largest first, until it fits"
Q4, one record of 3,154 bytes, 14 long keys with a number and 9 short keys with 100 letters. By the size of key and value: **20 rows moved, 14 of them made the record no smaller** (a number costs 20 bytes apart more than it does in place). By the size of the value, or by the gain: 3 rows. Each is a block of 4 KB. Both readings are "the largest". A tie is not settled either, so two builds write different volumes.
At the byte, one reading: 2,983 and 2,984 stay, 2,985 moves one row, down to 2,765. The arithmetic of 2,984 is right.
*Not said:* whether a row comes back when the record shrinks. If not, a file once over the bound pays the blocks for ever. If a row is set again it goes in place first (`set_attribute_once`) and may push ANOTHER row out: each save of one row can move a different one.
*Missing rule:* by gain; never a row that gains nothing; ties by key; when rows come back.

### 8. The four places are five
Restoring a kept version changes the contents and asks only `Want::Modify` (`restore_version_as`, `fs/unafs.rs:7970`). Section 11 names four places and says the mode is asked there and not inside that question. So a native program can put old contents into a 0444 file.
*Missing rule:* the list is made from the crate's verbs that change contents, not from the four.

### Smaller
* **9. The room charge (PAPER, from READ code).** `replace_fresh_need` counts a stored-apart row only by `attr_spills`, over 256 bytes (`fs.rs:4332`). Rows moved by the new rule are not in it, so a save can be promised room it does not have.
* **10. "Whatever its versions" (RUN of today's rule).** The 56 bytes are for a ring in one piece. Q6: with a record of 2,765 bytes there was room for a ring of 40 KB in the worst pieces and none for 76 KB (eight versions of 400 pieces). A large ring in scattered blocks can still leave no room, and without rule 4 that write has only an error to give.
* **11. `name` and `fc` (MODEL).** The design lists this reader (`fs/unafs.rs` 1550). What it does not say: with `name` not in place that code answers "no row", which is **public** for the FAT file. Q10: with a FAT name of 60 letters or more this comes at 29 grants, with 250 at 27; with an 8.3 name never. An older kernel cannot be corrected, and it reads such a volume. `name` and `fc` belong with the rows that never move.
* **12. Copies that lose the mode (PAPER).** A `.geode` archive of version 1 has no field for it, nor has `migrate_k8_into`. After a backup and restore 0444 is writable. Section 11 speaks of a native copy only.
* **13. "The command needs a clock that is set."** Is a battery clock one? If not, the machine of a09, for which the command is offered, cannot use it.
* **14. The new `chmod` answers ENOSPC on an over-full old inode**, by section 10. Then it is one of the files of finding 4, not of a test image.

## The sentence "a missing owner row means a public file"

**What the code does today (READ and MODEL, decisions by the real `pathauth_core`).** It is not quite that. An object without its own row takes the row of the nearest folder above it (`unsealed_row`, `fs/unafs.rs:7167`). Only when no folder up to the root has one is it public. On a native root the kernel puts
`machine` on `/` and `/home` at every boot, and that means: everyone reads, no program writes. An inode that cannot be READ is a doubt, and is refused. So the code is careful about "unreadable" and not about "gone": **a row that was there and is lost cannot be told from one that never was.**

| the row is missing on | what governs | a stranger | shown |
| :--- | :--- | :--- | :--- |
| a file in its owner's home | the home's row | still refused | Q1 |
| a file of another person in that home | the home's owner | refused; but the home's owner may read and write it, its own owner may not | Q1 |
| the home folder too | `/home`: `machine` | **reads**, does not write | Q1 |
| the top of a set-aside home | `/home` | **reads all inside that has no row of its own**; the seal is gone | Q1 |
| anything on a UnaFS volume without a row on its root | nothing | **reads and writes** | Q1 |
| the native row of a FAT file | nothing | public, by that function's own word | READ |

**How a row can come to be missing**

| way | possible? | exposes |
| :--- | :--- | :--- |
| never written: made by the kernel, or before rows existed | yes, and meant so | as the table |
| never written: a cut between "create" and "owner" | on a build without the split commit the two are separate commits (`vfs.rs:2306` to 2331, READ). With it, one | an empty file |
| the owner write refused (a full record or volume) | the create answers an error; without the split commit the file stays, without a row (READ) | an empty file |
| torn write | no: the row is in the inode, and the inode lands with its commit | |
| damage | **yes, 40 bits per row, unseen by `fsck`** (Q2) | as the table |
| dropped by an older build | not found: they keep rows they do not know | |
| moved apart | the design forbids it for the new rule, but the old rule still moves any text over 256 bytes, and **that row is then not found: public** (Q1). No name in use today is so long | as the table |
| moved apart and the pointer lost | then the key is in neither map: the same as gone | as the table |
| a hostile volume | it can write what it likes; it can also hide a row apart, so that `get_attribute` shows an owner and the check sees none | the volume's own files |
| archives | the kernel's restore leaves rows out on purpose; a restored file takes its folder's | as the folder |

**Weighed on its own:** yes, it is the wrong way round. "Never moved" makes the row safe from the new writer and from nothing else. Three small rules turn it: (1) `owner` found apart is a doubt, not "none"; (2) "public" is written down, as a row, so that no row at all is a doubt on a volume that carries a sign that
it was made under this rule; (3) finding 6's check. Rule (1) is one line in the walk and needs no format. Without (2) at least this holds: a file whose folder has a row is no more open than its folder.

## My eighteen, and the three ideas, against the new text

| first report | now | why |
| :--- | :--- | :--- |
| 1 brought back, sent forward | **worse** | a command makes the state; `mark_low`, scan and step 1 are unchanged (finding 1) |
| 2 a bad or foreign ctime becomes the mark | untouched | |
| 3 the slot rebuild too low | untouched | the sentence "then a sum fails" stands |
| 4 half a scan made final | untouched | |
| 5 the end refuses too much | untouched | |
| 6 flips unseen | half answered, **and it now costs more** | `len` 32 is three bits from 24, so that hole is closed. The magic's 64 are open, and the mode goes with them. "Each flip is seen" is still in the tests |
| 7 bad seconds sealed | **worse** | the same rule now also drops and seals the mode |
| 8 bit and mark part | untouched | |
| 9 damage before the trailers, repair frees live data | untouched | |
| 10 a visit before SR154 | untouched, a little worse | that build also drops the mode of what it writes; the design says so |
| 11 the root's check names no commit | untouched | |
| 12 a bad inode in the scan | untouched | |
| 13 the other slot is not "the commit before" | untouched | |
| 14 24 fitted, 28 not | answered | rows move; left over are the files of finding 4 |
| 15 the end guards marks only; programs with 64-bit nanoseconds | untouched | |
| 16 a whole-second clock | untouched | |
| 17 `lead` after a rebuild | answered | the field is gone |
| 18 apart does not always make room | half answered | the 40 bytes and the key are stated; the rule "largest first" does not use them (finding 7) |
| (a) room in every inode | taken, mostly well | moving is automatic, old full inodes are named. Not taken: that an always-written trailer makes its absence damage. Without a sign that an inode was written under the rule, the 64 bits stay unseen |
| (b) the mode apart from the times | **not taken** | it is in the same trailer under the same check (finding 2). Answered: old files, the default, replace. Open: archives, the save by rename |
| (c) bringing back | command, price and one question are there; the memory of it is not | finding 1 |

## What two programmers would build differently (new)

1. Mode bits set while bit 15 is not; bits 12 to 14 or bytes 26 and 27 not 0: bad, ignored, or kept?
2. "Largest": finding 7. Who releases the old block when a row that was apart is moved again.
3. An inode over the bound with nothing to move: refuse, or write it (finding 4).
4. Is a missing trailer in a v7 inode damage, or an old inode? Both exist, and nothing tells them apart.
5. `times back` with nothing else to commit, with a staged change open, or on a volume whose scan is not done.
6. "The kernel itself is not bound": also when it writes for a person's save? The kernel's name is what many native paths pass.

## The diff

* The format text changes one sentence, on FAT. The unafs crate is unchanged.
* f305fbe8f, FAT: a truncate to the size the file has now writes the last-write time. READ: the slot is read and compared under the directory lock and only bytes 22 to 25 change; an object without a name is left alone. I found no wrong write. Two effects: a call that did nothing and always succeeded can now fail
  (busy, a right taken away since the open, a failed write), and the time has steps of 2 s, so a stamp file emptied twice within one looks unchanged.
* **Nothing in it weakens what I had marked as holding.** The mark's fields still end at 120, aligned.

## Held

* **2,984** is the right sum, and the record at, under and over it behaves by the rule.
* **A torn write of a row apart, or of its pointer:** not possible within the crate's rules: the block is new, is flushed before the root, and the pointer is in the inode of the same commit. Snapshots, `fsck`'s count and the delete all count such blocks already.
* **Older builds and rows apart:** `get_attribute`, listings, the index, both archive writers and mica read them. I searched the tree for readers of the map in place: the design's list is complete, but for what finding 11 adds to one of its entries.
* **Today's build and a trailer of 32:** nanoseconds read right (Q8), the mode passed over.
* **Older builds and the mode:** from SR154 on they cannot write, so cannot lose it.
* An owner row of the wrong type is nobody's, and refused (Q1). A cycle or an unreadable folder above is refused.
* 0444 does not stop a Linux program: the design says so, and it is Linux's rule for user 0.

## Not read, not done

MODE-NEED.md; the shell's and Quarry's own save paths beyond `put_file_atomic` and `replace_root`; the Pi's FAT owner store beyond the one reader; exFAT and PTP; the kernel's cache of the owner walk under damage; the FAT change was only read, not compiled. The walk in the probe goes by parent ids only and leaves out the seal's climb and the older volumes' walk by path.
The probe's volumes are 16 MB in RAM.
