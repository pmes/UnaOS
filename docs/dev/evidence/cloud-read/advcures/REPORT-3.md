# Third cold read: CURES.md version 2, at c14c138ce

Read by sha: `CURES.md` whole ("v2:n" = its line n); the unafs crate and its diff since 654f6ff8f; the kernel's `fs/` diff and the parts named below; `linuxabi/meta.rs`. Nothing else of that branch.
**What I could not avoid seeing:** v2 quotes another reader, in lines 3, 4, 9, 180, 187 and rows F1 to F8 of section 11 (242 to 249). I judge the design's sentences, not those verdicts.

**RUN** = shown against the crate at c14c138ce, sources unchanged. **MODEL** = a rule of the text without code yet, written in the probe from its sentence. **READ** = read in code. **PAPER** = follows from the text.
Probe `probe3.rs.txt`, output `probe3-output.txt` (R1 to R15), in a scratch workspace with my cut manifest (no host parts). Nothing booted; the kernel's diff was read, not compiled.

## Verdict: build from it with named changes

The three rules of section 1 are right, and they do take causes away: 24 of my 32 earlier points are closed by a sentence, most of them because the thing that failed is gone. The mark and slot (section 3) can be built as written on a plain volume.
**Not before these six are in the text:** (1) what a repair may free on an inode without a seal; (2) snapshots, which ALLSEALED and "delete a damaged file" both forget; (3) writes before adoption, which drop modes and nanoseconds without a word;
(4) who may delete or save over a damaged inode, and what rights the new file has; (5) which inode "as it was" means in a save; (6) what "a later form" may change.

## 1. My findings against version 2

CLOSED = accepted and closed by the text. OPEN = accepted in words, the text still allows it. DIFFERENT = answered another way.

| # | verdict | the closing sentence, or what is left |
| :--- | :--- | :--- |
| A1 brought back, sent forward | **OPEN**, one road | "None of the three works out a mark any more" (v2:180) closes repair, slot and scan. Left: after a visit from before SR154 a volume with a battery clock takes every ctime under 2100 (v2:99), so 2099 comes back. "A sure clock passes over" does not help the machine `times back` is made for |
| A2 a bad ctime becomes the mark | **OPEN**, bounded | "a bound is enough" (v2:104): no longer shut, at worst 2099. A program's mtime still gets there (finding 7) |
| A3 rebuild from the other slot | CLOSED | "is never worked out from files again" (v2:13) |
| A4 half a scan made final | CLOSED | "a commit in the middle of the scan has nothing half-done to write" (v2:93). The price is finding 3 |
| A5 the end refuses too much | CLOSED | "Nothing is ever refused for a time" (v2:170) |
| A6 flips unseen | CLOSED for one flip | "all 32,768 single flips of a block are put right" (v2:38; I repeated it, R1). A lost last sector: finding 5 |
| A7 bad seconds sealed | **OPEN** for old inodes | "a damaged inode is not read, so not written back" is true of sealed ones. `--repair` seals every old inode as it finds it (v2:107); nobody can do better, but the text must not say the seal proves what was before it |
| A8 bit and mark part | CLOSED | "both come from one boolean" (v2:82) |
| **A9 a repair frees live blocks** | **OPEN**, and shown again | finding 1 |
| A10 a visit from before SR154 | CLOSED | "We see that it was there and say so; we cannot say which files" (v2:110) |
| A11 the root's check names no commit | CLOSED | the check "of bytes 0..116 of the slot" (v2:65). 24,200 cuts of one try over another: no mix (R14). "A generation is used once" is not true across a restart (the burnt number is only in RAM); harmless, because the check covers the mark |
| A12 a bad inode in the scan | CLOSED | "passed over ... named in the log" (v2:97) |
| A13 the other slot is not the one before | CLOSED | "is then taken, with its own mark and its own files" (v2:75) |
| A14 24 fits, 28 not | DIFFERENT, sound | rows move; what cannot move keeps whole seconds (v2:125). Left: only `fsck` says so (finding 9) |
| A15 the end guards marks only | CLOSED | "They are cut to 0 .. the last time" (v2:173) |
| A16 a clock of whole seconds | CLOSED | "also under a clock of whole seconds" (v2:162) |
| A17 `lead` | CLOSED | there is none |
| A18, B7 apart does not make room | CLOSED | "greatest gain ... Equal gains: the smaller key first" (v2:118) |
| B1 `times back` undone | as A1 | |
| B2 the mode lost with the trailer | CLOSED when ALLSEALED, else **OPEN** | "a damaged mode never reads as writable" (v2:48): findings 3 and 5 |
| B3 a native save goes round 0444 | CLOSED | "`Save` asks the old file's write bit ... carries over the old mode" (v2:151) |
| B4 31 to 41 grants | taking back: CLOSED; saving: **OPEN** | "Any other change is written: taking a grant back, a save" (v2:125), but finding 6 |
| B5 a damaged row apart locks its file | CLOSED | "It can be set, removed, and goes with its file" (v2:131) |
| B6 the owner row has no check | CLOSED for sealed inodes | "cannot happen unseen in a sealed inode" (v2:190) |
| B8 a fifth way to write | CLOSED | "a new verb that changes contents calls it too" (v2:153) |
| B9 the room charge | CLOSED | "so they cannot disagree" (v2:114) |
| B10 a large ring | CLOSED, but see finding 11 | "drops its oldest version until it fits" (v2:127) |
| B11 `name` and `fc` | **OPEN** | rule 3 "never go" against rule 1 "over 256 bytes goes apart": finding 10 |
| B12 archives | CLOSED | `una:mode` (v2:157) |
| B13 a battery clock | CLOSED for the command | "a battery clock is one" (v2:182); not for the scan, A1 |
| B14 `chmod` ENOSPC | CLOSED | "On an inode without room for the seal it answers ENOSPC" (v2:141) |

**"All eighteen are accepted"** is true of the words. A1, A2, A7 and A9 are not finished by them.

## 2. Findings

| # | what goes wrong | shown |
| ---: | :--- | :--- |
| 1 | A repair still frees a live file's blocks, and calls it clean | RUN |
| 2 | ALLSEALED makes every older snapshot damaged; a damaged inode in a snapshot blocks drop and repair for good | RUN + PAPER |
| 3 | Before adoption, writes drop modes and nanoseconds, and edits are missed | RUN + PAPER |
| 4 | "Can be deleted, or saved over" contradicts "refused to all but the kernel", and can make a private file public | PAPER |
| 5 | A lost last sector turns a sealed 0444 file into a clean old one | MODEL |
| 6 | The save of a file with 31 to 41 grants: refused, allowed or sealed, by three sentences | MODEL + PAPER |
| 7 | A time that a program set becomes the volume's mark | RUN |
| 8 | Order holds inside one volume only, and nothing says so | RUN |
| 9 | On a ciphered volume one bit is never put right, and costs a commit in more places than today | MODEL |
| 10 | A FAT file with a long name and an owner is refused to its owner | RUN + READ |
| 11 to 17 | smaller, below | |

### 1. A repair still frees live blocks (A9)
*The text:* "a repair then writes nothing (SR10912), its blocks stay held" (v2:43), "in code" (v2:232). It says what follows from "damaged", but for an inode without a seal never says what damaged IS; it leaves that to the code.
*R10, the present code:* old-form inodes of 40 to 400 pieces, one 512-byte sector of the block zero, 23 cases. In **4** the inode reads with all its pieces, `unread` is false, `fsck` names no damaged inode, `--repair` frees 21 blocks, all 21 the file's own, and then says clean. The next file written lay on 11 of them.
*Why:* the zeroed pieces decode as pieces of length 0. The guard looks for a hole behind a piece by "the next piece starts later" (`fsck.rs:179`), and the next one now starts at 0.
*And* every inode of every volume that exists is in the old form until someone runs that same repair (v2:107).
*Missing rule:* **a repair lowers a count only if every live inode is sealed and good, or, of an unsealed one, its pieces are in strictly rising order, each longer than 0, in the block and in the spill.** Else it holds. And an order: seal nothing and free nothing in one run on a volume with leaked blocks and an unsealed inode.

### 2. Snapshots
*ALLSEALED:* "when none is left the next commit sets bit 0 ... From then on a block without a seal is damaged" (v2:107). A snapshot holds the inode blocks of its day, and a repair rewrites only live ones. R4: 5 files, a snapshot, every live inode rewritten: 5 of 5 old blocks are still the snapshot's, unsealed.
Built as written, the bit makes every inode of every older snapshot damaged: no restore, no drop. If "none is left" is meant to count them, the bit never comes while an old snapshot lives. Both can be read.
*A damaged inode:* section 2 makes it an error of `read_inode`. "Its name can be deleted", and the next repair "can then also free the blocks, because every record is whole again" (v2:44, 45). Not if a snapshot shares the block, which is the usual case when there is one. R4, present code: `snapshot_drop` fails with the decode error (`fs.rs:6433`);
with only the snapshot's copy bad, `fsck --repair` answers an error and names nothing (`fsck.rs:484`). So the repair stays closed for the life of the volume.
*Missing rule:* a snapshot's inode is "old" when unsealed, whatever the bit; a snapshot with a damaged inode can be dropped, its blocks held as in the live case, and `fsck` names it.

### 3. Before adoption
*The text:* "Until it is adopted a volume is written in the old form: whole seconds, no seal, no mark, no bit, no mode" (v2:93), "nothing waits".
*(a) It drops modes.* A volume that was adopted, visited by a build from before SR154, and comes back is not adopted, but most inodes still have seals and modes. In the scan any save, rename or time of a 0444 file writes it without its seal: writable for good. Section 5 says the opposite: without a seal "only if the inode had no seal before" (v2:125).
*(b) It misses edits.* Output at S.2, source edited at S.7: both are stored as S. Today's round-up for such files is gone, and so are its warnings. This lasts for the scan (reckoned up to 8 min), for every session too short to finish it, and for v3 to v6 volumes for ever. No message.
*(c) R7:* with no mark, rule 2 or rule 3 of section 7? The code takes the clock. With the clock an hour behind the newest file, an edit gets T+0 and its output has T+3600: missed, during the scan, by the new build itself. The message blames "an older system" and comes only at the end.
*Missing rule:* an inode that has a seal keeps it (old builds ignore it, and it needs no mark); before adoption a time is never below what the file and the scan so far show, whether or not there is a clock; one line says that a build may miss an edit until the scan is over.

### 4. Who may delete a damaged file, and whose is the new one
"Access is refused to all but the kernel" (v2:42) and "its name can be deleted, or saved over" (v2:44). A person's delete asks the row of the file, which is in doubt. So either nobody but the kernel can use the new rule, or the check is skipped.
If it is skipped for a save: `Save` must ask the old write bit and carry over the mode and the owner rows (v2:151), and none can be read. Without rows the new file takes its folder's: a private file in a shared folder becomes readable. If the person saving becomes the owner, whoever may write in the folder takes over a damaged file of another.
*A folder:* R15: a damaged folder cannot be removed today, and its emptiness cannot be shown. If "its name can be deleted" covers folders, everything in it loses its path; if not, repair stays closed.
*Inodes 1 to 4 have no name.* R13: 1 or 2 in error: no create, no delete, no repair. 4: the volume does not mount for writing. Two flips in an unused byte are now enough for that. The catalog and an empty queue can be made anew; the text does not say so.
*Missing rule:* delete asks the folder and the administrator; a save over a damaged file gives the new one to the saver with NO read for others, never the folder's row; folders are named, not deleted, or their children go to a found-again folder; 2 and 4 are rebuilt.

### 5. The last sector
(d) "Neither, and no magic: an inode in the old form if the volume may still hold some". R3: a sealed 0444 file whose last sector (or last 40 bytes) is zero reads as a clean old one: whole seconds, no mode, and SR10912 has no objection, for there is nothing left to object to. The next write makes it so.
"A damaged mode never reads as writable" (v2:48) therefore holds only with ALLSEALED, which a volume of today gets only by `--repair`, never with an inode that cannot take a seal, and nothing asks the person to run it.
With one flip in the magic and one elsewhere, SR10912's word "bytes nobody read" does save it (R2: 128 of 128). The text does not say that the new build keeps that test for old forms. *Missing rule:* say it; and sealed inodes should be known by a second sign outside the last sector (a flag beside the meta trailer's magic costs nothing).

### 6. "The inode as it was"
A safe save makes `f.new` and gives it the old file's rows in `rename_over`. R12: `f.new` has 189 bytes and a seal; with 41 grants it has 3,998. By v2:124 the change "makes it larger and ends above the bound": **refused**. By v2:125 "a save" is written. By the same line, without a seal "only if the inode had no seal before": `f.new` had one. There are 98 bytes left, so a seal fits until pieces come.
Section 12 asks for the test ("41 grants: ... save") but not for its answer. *Missing rule:* in a save, "as it was" is the old file of that name.

### 7. A program's time becomes the mark
"Times a program sets ... never move the mark" (v2:173). Rule 3 with no mark: "after the latest of ... what the changed file, its folder and the root folder show". The code takes mtime as well as ctime (`fs.rs:2219`). R5: an archive sets mtime 2099; on a volume without a mark and with no clock that file is written: the mark is 2099; a battery clock comes up, and every new file is dated 2099 until `times back`.
*Missing rule:* rule 3 looks at ctimes only. The code's bound of 2100 is right and is missing in the text.

### 8. One volume only
Every rule here orders the times of ONE volume. R6: source on A, output on B, the clock's lock held at the edit: the edit gets A's last mark + 1 ns, from two hours before, and looks older than the output. The same without a held lock when B is ahead of the clock by up to a day (rule 1 leaves it so), or when one volume was brought back and the other not, or one is FAT.
*Missing rule:* a held lock gives "the last reading of this mount, or the mark, whichever is later"; and one sentence says that a build across two volumes is safe only when neither is ahead of the clock.
*Related (PAPER):* while a volume is ahead, all its times are 1 ns apart, for up to a day. A program that keeps times as microseconds, or as a 64-bit float (steps of 238 ns today), sees them as equal. A step of 1,000 ns would cost 1 ms per 1,000 changes.

### 9. A ciphered volume
The crate has one (AES-XTS, all but block 0). One bit of the medium becomes 16 bytes. R2: of 32,768 bits 1 was put right (a chance match of the check, not checked for being right), 32,639 are damaged, 128 have no magic. "It puts one flipped bit right" (v2:11) and "One bit costs nothing, in either part. That is better than today" (v2:76) are false there:
of a slot's sector 1,024 bits now lose the landed commit against 640 today. A flip in the empty part of an inode, harmless today, takes the file. *Missing:* say it. The rule can stay.

### 10. `name` over 256 bytes
R11: a FAT name of 86 Chinese characters is 258 bytes; the row `name` is stored apart by rule 1; SR10913 then calls it a doubt. READ: `native_acl_row_of` (`fs/unafs.rs:1548`) refuses, and `native_acl_scan` (1648) gives up the WHOLE list for one such row. Before SR10913 that file was public. *Missing rule:* rule 3 stands before rule 1, for `name` up to 765 bytes; a row that is already apart is read there.

### Smaller
* **11. History for 40 bytes (PAPER).** "A ring that leaves no room drops its oldest version": also on a `chmod` or a rename, where nobody saved anything. The crate's own rule is that versions go only by the cap of 8 or by a permit. Say it is only on a save, or say it in the log.
* **12. "A later form takes a new ROCOMPAT bit and a new magic" (v2:200) cannot work (PAPER).** This build finds no `UNAFSEA1`, so all such inodes are damaged; a slot with another magic or a reserved byte used is "not valid" (v2:201), so it does not mount. ROCOMPAT promises reading. Either: with an unknown ROCOMPAT bit an unknown seal is "later", read as old; or say that the next change is INCOMPAT.
* **13. Three flips (MODEL).** 70 of 6 million draws of three flips, 93 of five, were "put right" into a block that never was. So "anything worse makes the inode unreadable" is off by 1 in 65,000 for odd numbers. Fair for single faults; a repair must not write a `mended` block while other damage is present, and the log should keep the bit's place.
* **14. Section 9.** "A file never is more open than its folder" (v2:193) is false for a file with grants of its own; true only of a file without rows. "Lays a `machine` row on `/` at every boot": on a root that is read-only (a later build's bit) or that refuses the write, a missing row now means doubt for everything.
* **15. A chmod to 0444 while the file is open.** "The kernel asks in one function before each" verb: a native program that made the file, set 0444 and writes on is refused. Linux asks at open. Say which.
* **16. A save asked too late.** "Before anything is written": `put_swapped` (`fs/vfs.rs:4786`) writes `<path>.new` first and calls `rename_over` after. The question must stand there too, or a refused save costs a whole file's writing. And `rename_over` already takes a word, `Keep` (Person, Never, Program): say how the two go together.
* **17. A damaged slot after a visit.** A volume whose newest slot is lost falls back to the commit before it, though the lost one was answered as saved. It is as today, and the text says so; but nobody is told. One line in the log.

## 3. The four places solved differently

| seat's leaning | their reason, in my words | judgement |
| :--- | :--- | :--- |
| (1) an epoch in each inode: no | nothing reads old ctimes any more, so nobody can be misled by them | **Broken in two places:** the scan of a volume that was unlocked, with a battery clock (A1), and rule 3 without a mark (finding 7). An epoch would be too much for it; it is enough that `times back` leaves a sign an old build does not remove, or that the scan asks before it takes a date more than a day ahead of ANY clock |
| (3) neither rebuild: no | a slot without its whole mark is no slot, so there is never a commit without a mark | **Holds.** R14: 960 of 960 bits put right, no mixed slot. The price is stated, but for ciphered volumes (finding 9) |
| (4) a "scan owed" sign: no | the missing bit already says it | **Holds** for the mark. It does not say that this volume HAS seals and modes to be kept (finding 3a) |
| (7) a record of its own for the mode: no | damage of any kind closes the inode, the strictest answer | **Holds with ALLSEALED.** Before it, finding 5. And strict on reading is not strict on replacing: finding 4 |

## 4. What a time server may do to the clock

**Is leaving it open safe? For the format, yes:** no answer makes a volume unreadable or refuses a write. **For the order of files, no:** three rules silently assume that a clock which is `sure` is RIGHT.

| what the server does | what the rules then do |
| :--- | :--- |
| a step forward of years, later corrected | files of that time are dated ahead; rule 1 takes the mark back without asking. Outputs made then look newer than every later edit. `times back` asks a person for just this; rule 1 does not |
| a step back of years | rule 1 sends every mounted volume back at its next change; all edits until the correction look older than what was built. The correction does not mend them |
| the same during the scan | the bound for a `sure` clock, "more than 86,400 s past it" (v2:98), drops ALL true ctimes, and the low mark is written as good. Harmless once the clock is right, wrong if the next start has no clock |
| a step back of less than a day | rule 3: 1 ns apart, up to a day (finding 8) |
| a slew, a step forward of the right size | all rules hold |
| a correction of a day or more in a build | the build tool reads a time in the old epoch and sets it on an output in the new one: below |

*The assumption, by rule:* section 7 rule 1 (v2:164); section 4's second bound (v2:98); section 8 "a set clock takes it back" (v2:249).
*And the text's own hint fails:* "a step of more than a day from a server should need a person" (v2:183): on a machine without a battery clock the first answer after every start is such a step.
*The smallest rule, three lines:*
1. A server's answer makes the clock `sure` only if it lies less than 86,400 s from the running clock, or, when no clock runs, not before the latest mark of any mounted volume.
2. Any other answer may set the clock shown, but it is not `sure`: no volume goes back for it, and the scan uses the bound for an unsure clock.
3. A person who sets or confirms the time makes it `sure`. (A first answer too far AHEAD cannot be known; the message of v2:178 tells of it.)

## 5. The text and the code beside it

| cure | the text | the code | who is right |
| :--- | :--- | :--- | :--- |
| the floor | 7 rule 3 "every ctime the scan has taken"; "show" | ctime AND mtime, below 2100 (`fs.rs:2219`) | code on 2100, text's aim on ctime only |
| the same, `utimensat` | "One function gives every time"; the changed file is asked | `meta.rs:106` calls `stamp()`, which asks the root folder only. `stamp_of` (`fs.rs:2212`) was made for this and has no caller in the paths I may read | text |
| a held lock | rule 3: mark + 1 ns | `clock.rs` `of_look`, `fs.rs:2238`: the same | agree (finding 8) |
| a change given up | "takes its mark with it: the next one starts from the mark of the last commit" | only a mark that went BACK is put right; a higher one stays, by design (`take_last`, `fs.rs:2181`). R8: a change under a wrong battery clock is given up, the commit's mark is T, the mount's 2099, and the next file is dated 2099 with the clock right again | text; unless a program read the lost time, which should then be said |
| three stores compare the whole time | F7, "in code" | `appres.rs`, `apptrust.rs`, `attrfacts.rs` through `stat_fine`, `vfs.rs:120` | agree |
| repair frees nothing | "names it; a repair then writes nothing" | true of what it sees; finding 1. A snapshot's own damaged inode: an error, nothing named (finding 2) | text |
| a damaged inode releases its own block only | v2:44 | `release_inode` (`fs.rs:5288`) does; `rmdir_staged` (5361) releases what the short record names | text |
| the owner row | 9: unreadable is a doubt | `inode.rs:282`, `unsealed_row` (`fs/unafs.rs:7167`), the seal walk: the same | agree |
| no row up to the root of the native volume | "a doubt, not public" | still public (`fs/unafs.rs:7270`). The section does not say that this is not built | text |
| archives | "writes the other rows and says which one it left out" | `record_attrs_on` (4414) answers an error for the file | text; not built, not said |
| FAT truncate | F6: "its write error no longer fails the truncate" | so (`fat.rs:8165`, `openobj.rs:512`). But `openobj.rs:512` drops every answer without a word: refused as busy, the call says ok, the time is old and a build misses the emptied file | text's aim: log it |
| a row's last piece | 5: the check is a piece of length 0 with the check as its block | `fsck.rs:506` takes the LAST piece's end to find lost blocks: with the check there it looks at a random block | the code must change with the step; the text does not list it |

## 6. What two programmers would still build differently

1. A block whose check fits and whose magic is missing: good by (a), old by (d)?
2. Whether SR10912's test for unread bytes stays for old forms (finding 5).
3. `Doubt::look` "compares all 120 bytes": before or after the one bit is put right? If before, a commit is reported unknown that the next mount calls landed.
4. Rule 2 of section 7 when there is no mark: is "past the mark" true of everything?
5. `adopted` "never goes back to false in a mount": also after a `reload` that finds a root another machine wrote? By section 4's own table it must be read again.
6. Is a volume with a `mended` block clean? Does a repair write it while another inode is damaged?
7. "Rewrites them, 256 to a commit": with their old ctime? (It must be.) What if the disk is full, or snapshots hold the old blocks and each needs a new one?
8. "The volume may still hold some": while not adopted, too?
9. Does a mark written on a volume whose scan has ended also need every STAGED inode to be sealed?
10. Which volume is "the native volume" of section 9: the one booted from, or any that is formatted so?
11. `Save` for a native program that writes its own temporary file and renames it: it passes a 0444 file. Meant so?

**Numbers without a reason:** 256 inodes at a time and to a commit; 60 s for the message; 86,400 s, now in two rules that need not agree; the 14 and 12 bytes held in reserve, which by finding 12 cannot be used. With a reason: 2100, 2,976 (I get the same; 30 grants give 2,975), 2262.
**"Should":** "with eight tables it should be a few" (v2:39), not measured; "should need a person" (v2:183), section 4 above. "Reckoned, not measured" (v2:105) is honest.

## 7. Where the build tool is still deceived

It compares times read by path, sets atime = mtime = a time it read earlier, and renames over final names. After version 2 it can still believe something fresh that is not:

1. **Before adoption** (finding 3b): two changes in one second are equal. Always on v3 to v6.
2. **Before adoption, clock behind** (3c, R7).
3. **Two volumes** (finding 8, R6), or source on UnaFS and output on FAT.
4. **Across a day-back or `times back`.** The tool reads a time of 2099 from its start file, the volume goes back, the tool sets 2099 on a NEW output and renames it into place. That output is fresh for 73 years. "Until these are made again" (v2:177) is not enough: they were made again. No rule limits a set time against the mark, and the text lists no such case. It needs one line in the command's message: delete what was built.
5. **An old over-full inode** as source: whole seconds, no log line (v2:245 leaves it to `fsck`).
6. **A program of microseconds or floats** while the volume is ahead (finding 8).
7. **A restored version, an archive or `cp -p` with an old mtime.** As on every system; the ctime is new, but the tool does not look at it.

Not deceived any more: a mark lost to damage; a repaired volume; a lock held on a volume with a mark, within that volume; a full ring; a restart after round-ups.

## 8. Tried and could not break

* The check: every single bit of a block (R1), every double of 6 million (none good, none mended), the polynomial's test value.
* The slot: 960 bits; a second try cut at 121 places over a first of the same generation (R14). Burning a generation does not swap slots: the slot is chosen from the active one (`fs.rs:2846`).
* The piece of length 0: read, `fsck`, snapshot, drop, rename and delete under the present code, with a check smaller and larger than the volume (R9). No block lost.
* The inode id in a row's check: rows are passed on by value, not by pieces, so a save that changes the id writes them anew (READ, `replace_fresh`, `rename_over`).
* Today's and older parsers with a seal right behind the last part: the magic is none of theirs (READ).
* Adoption cut anywhere: next mount starts again. Bit and mark under a failed or given-up change: together.
* The arithmetic of 2,976, of the gain (key + 64), and the last time, 9,223,372,035 s.
* The day-back asked first: a volume at the last time comes back with any set clock.

## Not done

Nothing booted. I did not test the seven code cures as such; what R8, R10 and R11 show came from holding them against the text. Not read: `sys2.rs`, `dev.rs`, `sys.rs` at this sha (the design cites them), host tools, `vault.rs`, the Pi's callers of `native_acl_scan`.
The zeroed sector of R10 and R3 is a fault of the medium, not of a power cut: inode blocks land before the root.
