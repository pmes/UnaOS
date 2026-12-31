# Cold read of CURES.md (file times finer than a second), before its code

Read at 654f6ff8f. Read: `docs/dev/evidence/finetimes/CURES.md`, `unafs-records.md` whole, the unafs crate's time, root, commit, mount,
unwind, `fsck`, map and allocator code, its time tests, the kernel's clock hook and `utimensat`, and the crate at the commits before SR154,
at SR154 (7f33eba03) and at 227eb2e6a. No earlier report on this subject was opened. No kernel was built or booted.

**RUN** = shown by a host program against the present crate. **RUN-MODEL** = the design's rule, which has no code yet, written in the probe from
its own sentence and run on bytes the present crate made. **PAPER** = follows from the text. **READ** = read in code, not run.
The probe is `probe.rs.txt`, its output `probe-output.txt` (names P1 to P12). It ran in a scratch workspace: copies of unafs, crypto_core and
wholefile_core, unafs without `std` and with four path or host dependencies taken out of its manifest. No source line of the three was changed.

## Answer

The bit works: builds from SR154 on really cannot write. The rest should not be built as written. Six findings can lose the order of files,
or shut a volume to writing. Findings 1 and 2, the worst, have one root:
**the design treats "the highest ctime on the volume" as the same thing as "the highest time the volume gave". It is not.**

| # | what goes wrong | shown | cost |
| ---: | :--- | :--- | :--- |
| 1 | A volume brought back from a wrong date is sent to that date again by `fsck --repair` or a scan | RUN + PAPER | the person's repair undone |
| 2 | One damaged ctime, or one from an archive, becomes the mark; the volume then refuses changes | RUN + PAPER | volume shut to writes, by its own repair |
| 3 | The quick rebuild from the other slot gives a mark that is too low, and says nothing | RUN-MODEL | edits missed |
| 4 | A commit made while the scan is unfinished can put a half-scanned mark on the disk as good | PAPER | edits missed, for good |
| 5 | At the end of the range the refusal also stops deletes, repairs and some mounts | RUN + PAPER | volume does not mount, or cannot be emptied |
| 6 | 65 of the 224 bits of the new trailer can flip unseen | RUN-MODEL | the silent wrong order that section 5 is there to stop |
| 7 | Damaged seconds are kept as true and then sealed with a good check | RUN + PAPER | damage made permanent |
| 8 | The bit can be lost while the mark stays | RUN + PAPER | older builds may write again; a false message |
| 9 | One bit in a name's length hides every later trailer; repair then frees live data | RUN | file contents lost (exists today) |
| 10 | After a visit by a build before SR154 the loss is not limited to one second | READ | edits missed, by the whole set-back |
| 11 | The root's check does not name a commit | RUN | a mark of another commit can pass |
| 12 to 18 | smaller, below | | |

## The findings

### 1. A volume that was brought back is sent forward again
*Design:* `fsck` reports "`mark_low` when the mark lies below" the highest ctime, "`--repair` writes the mark"; a scan makes "the highest ctime" the mark.
*Against it:* R7a rule 3: a clock a person set takes the last time back, and "files stamped before that look newer than edits after it". So on
every volume that was brought back, ctimes above the mark are the correct state.
*Sequence:* clock 73 years ahead, one file made; clock corrected, next change takes the volume back. P1: mark = today, highest ctime 26,645 days
above it, `fsck` clean today. Under the design it is never clean again, and the repair puts the mark in 2099. The full scan (bit missing, or mark lost) does the same.
With a clock that a person or a server set, the next change takes it back again. With a battery clock it stays in 2099.
The test "every later time is above every ctime on the volume" cannot hold on such a volume either. The `times back` command makes exactly this state on purpose.
*Missing rule:* the disk must say that the volume was taken back (and to what), and a ctime from before that is no witness for the mark.

### 2. One bad or foreign ctime shuts the volume
*Design:* the ctime scan and `mark_low`, as above; "a mark past [the end], read from a disk, is a lost mark: section 6"; a change past the end is refused.
*Sequence A, damage:* the seconds of R7 have no check of their own. P4: of the 64 single flips in one ctime, 26 put it past the last second there
is and 14 more put it over a day ahead. `fsck` was clean for the one it was asked about (bit 40).
*Sequence B, an archive:* `set_times` takes any `u64` as ctime (`fs.rs:7306`), and both unpackers hand it the archive's value unchecked
(`handlers/geode/src/lib.rs:226`, kernel `fs/geodew.rs:291`). P6: 253402300799 and `u64::MAX` are stored, `fsck` clean.
*Then:* `fsck --repair`, or any scan, takes that ctime. At the last second: every later change is refused. Past it: the mark is "lost", so section 6 is run,
which finds the same ctime again. The design names no end to that circle. Setting the clock helps only if the day-back rule is asked before the refusal
(the text does not say which comes first), and by finding 1 the next repair undoes it.
Section 5 makes it worse: where its new check SEES that seconds and check disagree, nothing says the scan must leave that inode out.
Stopping the restore of ctime, as the design prefers, closes B for new restores only; volumes already restored to keep theirs.
*Missing rule:* a scan takes no ctime from an inode whose times are in doubt, and none beyond a stated bound; what it left out is said.

### 3. The quick rebuild can be too low without a word
*Design, 6 step 1:* blocks of the old root "can have been written over after it, by a commit that did not land; then a sum fails, and it is step 2".
*Against it:* the root names the top node of the inode map by block number only; there is no sum for it in the root (`root.rs:124`, `imap_block`). The node's own check
(`maptree.rs` `is_paged_node`) says it is A top node, not WHICH. Allocation is first-fit (`refmap.rs`, `allocate`), so commits of one shape use the same places
in turn, and the lost commit's top node lands exactly where the old one was, whole, with whole leaves under it.
*Sequence:* commit g; commit g+1 saves file a, and its slot write leaves the record whole and the mark not (test b04's case, which the design now calls Landed);
commit g+2 saves file b, its blocks reach the disk, power goes before its root is written. The old root now leads to g+2's map. File a stands at the same place in both maps, so
it is passed over.
*Shown (P2, P2b):* on volumes in steady use, 273 of 432 cases gave a mark that was too low with no sum failing, 139 were right, 20 failed a sum.
When the lost save was of ANOTHER file than the last one, 273 of 288 were too low. On freshly made volumes the shapes differ: 0 of 108 too low, 107 failed a sum.
In the printed case the volume mounts and `fsck` is clean today. The probe's volumes have an inode map of one top node.
"The mark is set right by the commit after it" is thus the very moment of danger, since that commit is the one that overwrites the witness.
*Missing rule:* step 1 may be used only if the old top node is proven to be the old root's (a sum of it held in a root), else step 2.

### 4. A half-finished scan can be made final
*Design:* a change that cannot wait "is given a time from the clock or the highest ctime seen so far, and the mark is raised at the end"; the bit is set "with the next commit";
"bit set, mark good: go on".
*Silent:* what mark and which bit that urgent commit writes. If it writes the provisional mark, as every commit writes `self.last` today (`fs.rs:2783`), it is a valid
`HS2` mark tied to a valid root. Power lost before the scan ends: the next mount sees a good mark and never scans again. If it also sets the bit, the sign of the
older build's visit is gone. The kernel's log makes this commit likely, and the design reckons 8 minutes for 100,000 files on a slow disk.
Also silent: what `reload` does to a scan under way (the kernel reloads its mount after an abandoned change, `mount_refresh`).
*Missing rule:* no commit writes the mark or sets the bit until the scan has ended; until then it writes a root that says "unfinished".

### 5. The end of the range refuses more than it means to
*Design:* "deletion must work, and gives the folder the last time again. That is one exception."
*Against it:* a delete also stamps the catalog: P7, inodes 1 and 2. Emptying the reclaim queue stamps inode 4 (`fs.rs:6496`), and that is
done inside the mount, whose error is the mount's error (`mount_keyed`, `fs.rs:1608`). P7: a mount with a queue left behind did give a new time. So on a volume at the end of its
range: a delete is refused at the catalog if only the folder is excepted; a volume with a queue left by a power cut does not mount for writing at all, though it is sound;
dropping a snapshot is refused; `fsck --repair` is refused wherever it rewrites the catalog. An older queue also meets section 4's "the first change waits for the scan": the
mount itself is then that change.
*How a volume gets there:* not by the clock a person types (`date -s` stops at 2107), but by finding 2 or by a disk made to do it: the marks are not secret, anyone can write a valid one.
*Way out:* the day-back rule, if asked first and if the clock was set by a person or a server; none on a machine with a battery clock only.
*Missing rule:* the times of the volume's own inodes (1 to 4) never refuse a change; the day-back rule is asked before the refusal.

### 6. "Each flip is seen" is false for 65 of 224 bits
P3, each bit of the 28 bytes flipped once: 159 seen. **64, the whole magic:** the trailer reads as absent, which is a clean state; no `ns_bad`, no `bad_times`, the time falls to
the start of its second in silence. (RUN on the present crate too: .9 s became 0, `fsck` clean.) **1, bit 2 of `len`:** 28 is 24 with one bit more, and
"the new build reads a trailer of 24 without a check". The values are still right then, but the check is off: a second flip is accepted in 88 of 96 places.
A hostile disk needs neither: it writes 24, or computes the check, which has no secret.
*Missing rule:* all bytes after the last part must be 0; a trailer of 24 is taken only if the 4 bytes after it are 0; otherwise `ns_bad`.

### 7. Damaged seconds are believed and then sealed
*Design:* the check covers the seconds too, "so a trailer beside seconds it does not belong to is seen too"; then "three times of whole seconds", and
"the next write of the inode writes a good trailer"; `--repair` "rewrites those inodes".
When the fault is in the SECONDS, this throws away the good part and keeps the bad one. "What it costs: the time reads as the start of its second" is then false:
the time can be off by any amount. A rename or a repair then writes the wrong seconds under a new, good check, or with no trailer, and no later reader can know.
*Missing rule:* a failed check means all of the inode's times are in doubt; a repair keeps that doubt visible or asks; it never seals the seconds as good.

### 8. Bit and mark can part
*Design:* the bit is "set by the first commit of a build that gives nanoseconds, and carried on by every commit".
An abandoned or failed change puts the ROCOMPAT word back to the committed root's (`fs.rs:6063`; `reload_under`, `fs.rs:6134`), but keeps the mark in RAM on purpose (`take_last`, `fs.rs:2157`).
P11, with the VERSIONS bit in the new bit's place: after `reload` the bit is 0 and the mark is still raised. If the bit is set once, at the end of the scan, and the first change
fails, all later commits write a valid mark with no bit. Older builds may then write the volume, and every mount scans and says "an older system wrote this volume", falsely.
"No bit, valid `HS2` mark" is a state the design does not list.
*Missing rule:* the bit is worked out in the commit itself, from "this root carries a mark", never remembered.

### 9. Damage before the trailers, and a repair that destroys (exists today)
P10: a file of 400 pieces, one bit of the name's length flipped. The parts after the name are looked for at the wrong place and all read as absent: 123 pieces instead of 400, no
nanoseconds, no error; the end of the file reads as other bytes. `fsck` reports 279 leaked blocks and a bad link. **`fsck --repair` frees the 279 live blocks**, writes the
short list back and then calls the volume clean. Section 5 makes "absent" the answer for more kinds of damage, and offers `--repair` for them, so more people will come this way.
*Missing rule:* the same as in 6 (non-zero bytes after the last part = damage), and such an inode is never rewritten nor its blocks freed by a repair.

### 10. What a build before SR154 costs
The design's sentence is "its order inside that one second is lost". A build before SR154 takes the clock as it is (`clock::now()`, READ at 7f33eba03~1) and has no last time. With its clock
behind the volume, by a set-back or a volume that is ahead as in section 9, a source edited there is older than the outputs by all of that. The scan cannot see it, and the message says "inside one second".
Second, such a visit writes `flags` without the bit (READ, `flags: self.root_flags`), so it unlocks the volume for ALL builds up to today's. "Builds from SR154 on: cannot write" holds only until then.
Detection still works, and an `HS1` mark from a build in between is only a lower bound, as the design has it.
Third, a volume formatted by the new tools carries the bit from birth, so every system installed today can only read it. On a root volume that includes saving accounts (`fs/users.rs:6183`).
*Missing rule:* say in the message how far behind the newest file is, and do not promise one second.

### 11. The root's check does not name a commit
*Design:* "the root's check covers the generation and everything else". It covers block numbers, not contents. P5: two different commits on one tree, 9,000 s apart, had the same 80 bytes, because allocation repeats.
So "a mark of another commit beside this root fails its check" is not always true: after a failed write of a slot, a second try of the same generation can have the same check. It needs a slot write that left the
second half of its bytes first, so it is rare; but the "impossible" is relied on. This also bears on comparing 80 bytes in `Doubt::look`: that is safe only because the identity check follows.
*Missing rule:* the mark's check also covers something that differs per attempt, or the sentence is corrected.

### Smaller
* **12. A bad inode in the scan (PAPER).** Not said. If the scan stops at an unreadable inode, one bad sector bars every change for good; if it passes over it, the mark may be too low. Say which, and say it in the log.
* **13. What step 1 does when the other slot is not "the commit before, with a mark" (PAPER).** After an older build's visit that slot has no mark; it can be torn; on a volume just migrated from v6 its map has the
  old shape without sums. Each must go to step 2. The design speaks only of a v6 volume.
* **14. 24 fitted, 28 does not (RUN, P9).** A file with 0 to 3 bytes left after its trailer keeps its nanoseconds today. After the change its next rename or attribute cuts its mtime to the second. The bound is stated, this loss is not.
* **15. The end of the range guards marks only (RUN, P6; PAPER).** A ctime or mtime of `u64::MAX` is still handed to programs as -1; `utimensat` can store any year (`linuxabi/meta.rs:92`). And "every Linux program can read" the year 9999 is too much:
  programs that hold a time as signed 64-bit nanoseconds end in 2262, ninja among them (from knowledge, not checked here). The design notes that such times "are not used here", which covers UnaOS and not its guests.
* **16. A clock of whole seconds (RUN, P12).** An embedder with `set_clock_hook` gives ctimes above the mark and records nothing: file b at +500 s, mark +0, the later file c at +0. Under the design that is `mark_low` on a sound volume. Only tests in this tree use such a clock.
* **17. After a rebuild, `lead` has no stated value (PAPER).** With 0, every lost mark gives a file without room two more round-ups.
* **18. "Stored apart" does not always make room (RUN, P8).** With a 3-letter name, a value kept apart costs 43 bytes of the record and an Int in place costs 23. Only a text of 21 bytes or more gains. Many small values still fill an inode, so "it need not exist" is too strong.

## What two careful programmers would build differently

1. Byte order and width of what the trailer's check runs over: the id, and the order of "the three seconds of R7". The table gives none. The same for the byte order of the new mark's fields; R1 lists the sections it governs, and R12a is not among them.
2. A trailer whose `len` is 25, 26 or 27: bad, or an old one with a tail? And bytes past 28 in a longer one: nothing checks them.
3. Bytes 103 and 104..112 "0": refuse, ignore, or keep if not 0? `lead` of 3 to 255? `version` 0?
4. "A higher version is read as far as it is known": the check must then stay at 112 for ever, over 72..112. Not said.
5. Bit not set, but a valid `HS2`; bit set, but `HS1`.
6. "The first commit of a build that gives nanoseconds": also one that gave no time (a grow, a key change, the migration's first of two)? One with no clock?
7. Whether a mount that writes nothing (`mount_view`, `mount_keyed` on a read-only volume) scans or speaks.
8. A round-up in a file without room at the last second: refused, or its own second again?

## The older builds, checked in the code (READ)

| build | with the new bit | with the other new bytes |
| :--- | :--- | :--- |
| before SR154 (7f33eba03~1) | mounts and writes; the bit is gone at its first commit | never looks past byte 80; writes zeros there; drops the trailer of an inode it rewrites |
| SR154 (7f33eba03) and 227eb2e6a | mounts; **really** cannot write: `write_gate` stands at the head of `commit`, `txn_guard`, both key-slot writes and `fsck --repair`, and the mount leaves the queue alone; `grow` meets it at its commit, before block 0 | not looked at |
| today (654f6ff8f) | the same, by `standing_gate` | `HS2` reads as "none"; a trailer of 28 is read, its check is not |
| the new one, older volumes | findings 1, 2, 4, 12, 13 | a trailer of 24 is believed as it is (finding 6) |

**Ways to have no valid mark that are not an older build:** a slot write that errs between 80 and 120; a flip in 80..120; a fresh volume made with no time given; a mark past the end; a hostile disk. With the bit set the design calls all of these damage, which is
right. With the bit not set it blames an older system: false for a fresh volume of a whole-second clock and for finding 8.
**An older build's write that leaves a valid-looking mark:** not found for builds before e565; they write the whole sector. An e565 build leaves `HS1` only when the bit is gone, and that is then a lower bound.

## The three additions

**(a) Room for the trailer in every inode.** A good idea, and best taken in the same step. On the disk: 28 bytes inside a block that is there already, no new block, except that a file near the edge spills its pieces a little sooner. It does NOT make the
state stop existing: inodes already full stay so until rewritten, and a rewrite must then move an attribute out or be refused. If it is refused, a save, a rename or a delete's folder update fails because of an attribute, which is worse than a lost nanosecond; so moving
out must be automatic, and must allow for finding 18. The code for "no room" must stay for old volumes. A gain nobody claimed: if the trailer is always written, even with zeros, "absent" becomes damage and finding 6's 64 bits are seen. It needs its own sign that an inode was written
under this rule, since the volume's bit is set while old inodes remain.

**(b) Mode bits in the same step.** The bit and the timing fit; the trailer does not. The rule of section 5 is "damaged = absent", harmless for a time and wrong for a permission: one flip would make a read-only file writable. So mode needs its own record, its own check and its own answer to damage. Also to be
fixed before the bytes: what a file without a mode has (every file there is today; it must not read as 0); what a build that knows the bit but not the mode does; whether replacing a whole file keeps it (`replace_fresh` makes a new inode); archives, which have no field for it in v1. A read-only file still can be renamed over or deleted, as on Linux; say so.
Cost: a few bytes per inode, and today's refusal in `chmod` (`linuxabi/sys2.rs:36`) can go. Older builds cannot write, but they read, and will not honour a mode that forbids reading.
I would reserve the place now and define it apart.

**(c) Bringing a volume back: whoever may set the clock, plus a command for any difference, no question.** No byte is planned for it, and that is the fault: it makes finding 1's state, and nothing on the disk protects it from the next scan or repair. With findings 1 and 3 open it is undone in silence. New holes: a time server counts as someone who may set the
clock (`unafstime.rs:40`), and a plain SNTP reply is not signed (the client does check the sender and its own mark in it), so whoever sits on the path can send all mounted volumes forward and back, losing the order each time; on a volume that several people use, one person's command costs the others an edit without a word to them; a command for ANY difference also takes a small, wanted lead away
in the middle of a build. No question on the screen is right, but the command must print what it costs, and the volume should remember that it happened. It is the only way out for a battery-clock machine, so it is needed; take it after finding 1's rule, not before.

## Tried and not broken

* A mark of the slot's previous commit left behind by a torn write: its generation differs, so the check fails. The tie works for the case it was made for.
* A tear at any place in 72..120: old root, or new root with no mark, never a new root with a half mark, but for finding 11.
* An error in the slot write with the other slot damaged too: the old record is put back with its mark (`write_slot` of the record in RAM).
* The bit against every build from SR154 on, as above. The bit under grow, encryption (`encipher` copies the root block) and v6 migration: carried.
* A name, attribute or version ring made to look like a trailer: not reachable while the lengths before it are right. Only damage or a hostile disk moves the place, and a hostile disk can write a valid trailer anyway. The check covers neither the place nor the whole block; I found no harm from that beyond finding 9.
* 253,402,300,799 is 9999-12-31 23:59:59 UTC. The new fields do not overlap, are aligned to their size within the sector, and end at 120 of 512. No overflow found below the bound.
* A v3 to v5 volume: no bit, no mark, no scan. Consistent.

## Not looked at

What an older kernel does at boot on a root it may only read, beyond the accounts store. Speed: the design's block counts and times were not measured again. The kernel's split commit under the new rules, since there is no code. The probe ran on RAM volumes of 16 and 64 MB.
