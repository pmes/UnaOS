# Cures for the file times' format: faults 4, 5, 6 and 9; room for every inode; the mode (design, no code)

Second version. New: section 10 (no inode without room), section 11 (the mode); section 9 is decided; the trailer is 32 bytes, not 28.

Base: `exec-finetimes` after SR10900 to SR10911. The faults are those of `docs/dev/evidence/cloud-read/advtime/REPORT.md` (branch
`exec-rmbp-advtime`). The rules are R7a and R12a of `docs/dev/OS/09_FILESYSTEM/unafs-records.md`. Nothing here is built. RUN = seen in a host test. READ = read
in the code only. Everything else is a proposal.

"The mark" = the highest time given (R12a). "The trailer" = the nanoseconds in the inode block (R7a). "The bit" = the new feature flag of
section 4. An "e565 build" = one that has SR10806 as it was at e565e58a3.

## In short

| fault | cure | new bytes |
| :--- | :--- | :--- |
| 4 older build writes | a flag older builds already obey: they mount the volume read-only. For builds too old to obey it: detect, scan, repair forward, say so | 1 flag bit |
| 5 one bad bit | a trailer that does not check out is no trailer; it gets a check of its own | trailer 24 -> 32, with the mode |
| 6 mark not tied | the mark's check covers its root's check; a lost mark is rebuilt from what the last commit changed | mark 32 -> 40 |
| 9 far ahead, end of range | a bound on marks from a disk, an error at the end, a line at mount, `times back <volume>` | none |
| 2, 3, 10, 11 no room | every inode keeps the trailer's 32 bytes; attributes past the bound are stored apart | none |
| chmod is not true | the mode is stored | 2 of the 32 |

I would take the format step now. Volumes with these records exist only in test images. Later every one of these needs a migration.

## 4. An older UnaOS writes the volume

**What the code has** (READ). `flags` in the root record holds two feature words: bits 2..31 INCOMPAT (since SR159: an unknown bit refuses the mount) and
bits 32..63 ROCOMPAT (since SR154, commit 7f33eba03 of 2026-10-19: an unknown bit mounts the volume read-only). The history of v3 to v5 has no such word;
those steps changed the superblock's version, and an older reader refuses a version it does not know.

**What a 227eb2e6a build does with an unknown ROCOMPAT bit** (READ in that commit: `root.rs` `ROOT_ROCOMPAT_KNOWN = VERSIONS`, `fs.rs` `write_gate`). It mounts. Reads work.
Every write, every commit and `fsck --repair` answer `ReadOnly(<the bits>)`; `fsck` without repair still reports. So the field exists, and
the older builds we have honour it. It simply was not used by SR10806. An e565 build does the same, since it does not know the new bit either.

| | (a) the bit | (b) a number in the mark | (c) both |
| :--- | :--- | :--- | :--- |
| builds from SR154 on | cannot write: no fault | can write; seen afterwards | cannot write |
| builds before SR154 | ignore it and write | seen afterwards | seen afterwards |
| a source it only renamed (a03) | does not happen | its nanoseconds are gone for good | only from before SR154 |
| price | the volume is read-only under an older system | a scan after each such visit | both, the second hardly ever |

**Proposed: (c).** (b) needs no number of its own: an older build writes the whole 512-byte sector and leaves zeros where the mark was. So
"the root has no valid mark" IS the detection, once section 6 ties the mark to its root.

* ROCOMPAT bit 1 (flags bit 33), `FINETIMES`. Set by the first commit of a build that gives nanoseconds, and carried on by every commit. Never cleared.
* Bit set, mark good: go on.
* Bit set, mark missing: damage, not an older build. Section 6.
* Bit not set: this volume was last written by a build that knows no mark, or it is a volume of v6 or v7 that never had one. Before the first time is
  given: find the highest ctime by a full scan (below), make it the mark, set the bit with the next commit. Say once: "an older system wrote this volume:
  file times inside one second may have lost their order".
* v3 to v5 volumes keep no times. No bit, no mark, no scan.

**The scan looks at ctime only.** mtime can be a program's own. ctime is the volume's, with one exception: an archive's unpack puts ctime back too (`set_times`,
geode). Such a ctime in the future would become the mark. The order still holds then; the volume is ahead, as in section 9. **This changes a promise:** R7a says a
time a program set never moves the mark; after a scan it can. Probe a11 sets such a ctime by hand and asserts the opposite, so a11 would have to be changed to
set mtime only. The other way, not to restore ctime from archives, is cleaner. Linux has no call that sets ctime at all. I would do that, and a11 can stay as it is.

**What cannot be cured.** After a visit by a build from before SR154, a file whose inode it rewrote has whole seconds. Which files those are is not known: a
file without a trailer may always have been without. Its order inside that one second is lost. a03 and part of a04 imitate exactly such a build, so
a03 cannot become green as it stands. It would become two tests: the bit stops a build that obeys it; the visit of one that does not is said.

**Rollback.** With the bit, a person who starts an older UnaOS can read the home volume there but not write it. That is the point of the bit, but
it is felt.

## 5. One flipped bit

**What the probe did** (RUN, b03). It set bit 30 of `atime_ns` in one file. The value passed 1,000,000,000, `apply_ns` answered an error, and the error became the
inode's: no read, no write, no delete, `fsck` stopped for the whole volume, and with the same bit in inode 4 the volume did not mount.

**The least rule that makes it harmless:** `apply_ns` cannot fail. A trailer with a wrong length, a value past the second or a wrong check is "no
trailer": three times of whole seconds, and a mark in RAM on that inode (`ns_bad`). No byte of the disk changes for that rule alone.

* The first such inode of a mount is said once, by number and name.
* The next write of the inode writes a good trailer, or none. Nothing has to be done for the repair.
* `fsck` gets a list `bad_times` that counts against `is_clean`; `--repair` rewrites those inodes.
* Inode 4 mounts, as every other one: the rule sits below all of them.
* Bytes after a damaged LENGTH: the trailer is the last part, so nothing behind it is lost.

**Does it need its own check?** Yes, I think. Without one only a value past the second is seen: a flip of bits 0 to 29 mostly gives another legal value, and
the time moves by up to 0.54 s without a word. That is a wrong order, silently, which is the worst kind. The check is 4 bytes, and 24 bytes have no 4 to spare. The mode of section 11 lies in the same trailer:

| off | len | field |
| ---: | ---: | :--- |
| 0 | 8 | magic `"UNAFSNS1"`, as now |
| 8 | 4 | `len` = 32 |
| 12 | 12 | the three values, as now |
| 24 | 2 | mode (section 11); 0 = not given |
| 26 | 2 | 0 |
| 28 | 4 | check: FNV-1a 64 over inode id, the three seconds of R7, and bytes 0..28, folded to 32 bits (high half xor low half) |

* The check covers the seconds and the id, so a trailer beside seconds it does not belong to is seen too.
* `len` is already the version field: a reader takes the first bytes it knows and passes over the rest. A separate version number would say the same twice.
* A bad check loses the mode with the nanoseconds: the file is "not given" again. Who may use a file is not touched by that; it is in the owner row and the grants.
* The room is section 10's matter: every inode has it.
* An e565 build reads a trailer of 32 correctly (RUN: `a_longer_trailer_is_read_and_a_broken_one_refused` has a length of 40), and would write 24, if the bit let it.
* The new build reads a trailer of 24 without a check, as now, but by the rule above. It writes 32 at the next change.
* A build of 227eb2e6a stops before the trailer, as now.

What it costs: for a file whose trailer is bad the time reads as the start of its second. If it was a source edited in the second of its last build, that
edit can be missed. The line in the log names the file.

## 6. The mark and its root

**The tie.** The root record ends with its own check at bytes 72..80. The mark follows at 80. The mark's check is taken over bytes 72..112 of the sector,
the root's check included. No generation has to be stored: the root's check covers the generation and everything else.

| off in the sector | len | field | now |
| ---: | ---: | :--- | :--- |
| 72 | 8 | the root record's check, unchanged | the same |
| 80 | 8 | magic `"UNAFSHS2"` | `"UNAFSHS1"` |
| 88 | 8 | `secs` | the same |
| 96 | 4 | `ns` | the same |
| 100 | 2 | `version` = 1; a higher one is read as far as it is known | 0 |
| 102 | 2 | 0 | 0 |
| 104 | 8 | 0, kept free | the check of 80..104 |
| 112 | 8 | FNV-1a 64 of bytes 72..112 | not used |

* A mark of another commit beside this root fails its check. It is lost, not believed (b01b, b04 at 80).
* The first version kept the count of round-ups here. With section 10 there are none, and SR10906's guess from the mark's nanoseconds goes too.
* 227eb2e6a reads bytes 0..80 and sees no difference. An e565 build does not know the magic and reads "none"; the bit keeps it from writing.
* The new build still reads `UNAFSHS1`, once, on a volume without the bit, as a lower bound for the scan. If we agree that test images may be
  thrown away, that line can go too.

**A lost mark is rebuilt at mount.** In the order of cost:

1. *The other slot.* It holds the root and the mark of the commit before. The true mark is that one, or a ctime of an inode the last commit wrote. Those inodes are the ones
   whose place in the inode map differs between the two roots. Both maps are trees with sums (v7), so equal subtrees are passed over whole. A v6 volume has no sums: step 2.
   The blocks the old root names cannot have been given out again before the last commit landed (K8a). They can have been written over
   after it, by a commit that did not land; then a sum fails, and it is step 2.
   Cost: the changed paths, and one block for each inode the last commit wrote. Mostly under 100 blocks.
2. *The full scan.* One block read for each inode, counted: 10,000 files in 40 folders, 10,000 block reads (RUN, in memory; the mount itself
   read 27). The crate's own work is 3 us an inode there; the disk is the cost, reckoned here and not measured:
   On a disk that answers a read in 0.1 ms, 100,000 files are 10 s; at 5 ms a read it is more than 8 minutes. That is too long inside the
   volume's masked hold. So it is not done there at one go: at most 4,096 inodes at mount, the rest in pieces between other work.
   Until it ends the volume is mounted and can be read; the first change waits for the end, with a line that says why. A change that cannot wait
   (the kernel's own log) is given a time from the clock or the highest ctime seen so far, whichever is later, and the mark is raised at the end.
   The other choice was a second copy of the mark, in the superblock. It costs a second write for each commit and is torn on its own. I would not.

Without step 1 a wrong mark needs a sector that did not land whole, so all of this is rare. The full scan is met once by each volume that has no bit.

**A save that landed is not left in doubt.** `Doubt::look` compares the whole `RootRecord`, `last` included (READ, `fs.rs:1160`). It should compare the 80
bytes of the record. This needs no format change. Then b04 cut at 80 and at 96 answers Landed, and the mark is set right by the commit after it or by the mount.

**`fsck`** walks every inode anyway. It keeps the highest ctime and reports `mark_missing`, or `mark_low` when the mark lies below it. Both count against
`is_clean`. `--repair` writes the mark.

## 9. A mark far ahead, and the end of the range

**The end.** The last second a volume gives is 253,402,300,799 (the end of the year 9999; every Linux program can read it, and `i64` nanoseconds are not used here).

* A mark past it, read from a disk, is a lost mark: section 6. This ends the time of -1 of b02.
* A change that would need a time past it is refused with an error of its own (`TimeRange`; EOVERFLOW for a Linux program). Never a wrap, never a
  second held while the nanoseconds go to 0. Files can still be read and deleted: deletion must work, and gives the folder the last time again. That is
  one exception to the strict order, on a volume that is out of time.
* No arithmetic can overflow below that bound.

**What a person sees.** Once at mount, when the clock is known and the mark is 60 s or more ahead of it: "file times of this volume are 73 years ahead of the clock
(2099-12-30); new files get that date. If the clock is right: times back <volume>". Today the line comes only with the first change, and has only seconds.

**What a person can do today** (READ). Set the clock by hand (`date -s`). That counts as a clock a person set, and the next change takes the volume back, if
the mark is a day or more ahead. No time server is needed. Nothing says so, and nothing helps when it is less than a day.

**The wild reading of a battery clock (a09).** The mark follows any clock forward, however far. A machine that was off for two years is not to be told from a clock that is two
years wrong. I propose no rule that disbelieves a clock. A person decides, with `times back`; a09 is changed to show that.

### Who may bring a volume back: decided by the seat, as design

* Whoever sets the clock, as now: when the volume is a day or more ahead, the next change takes it back.
* `times back <volume>`, for any difference. Only who may set the clock may give it. It says what it costs and asks once:
  "New files will look older than those made in the wrong time, until these are made again. A build can miss an edit once. Go on?"
* No question on the screen at mount; only the line above.
* The command needs a clock that is set. It makes the clock's time the mark, in a commit of its own. It changes no file.

## Old and new volumes together

| volume | today's build | the build proposed |
| :--- | :--- | :--- |
| v3 to v5 | no times | the same, no bit |
| v6, v7 without nanoseconds | the changed file's own time stands in for the mark | one full scan, then mark and bit |
| of an e565 build (`HS1`, trailer 24, no bit) | read as is | trailer read; mark is a lower bound for one scan; then `HS2`, 32 and the bit |
| of the proposed build | mounts read-only: does not know the bit | read as is |

## Tests I would write

* 4: a volume with the bit under a build whose KNOWN mask lacks it: mounts, reads, refuses a write, the bytes unchanged. A visit that strips the bit, both marks and some trailers:
  every later time is above every ctime on the volume, with the clock 1 s and one hour behind, with none, also for `touch`; said once. a04 green; a03 split in two.
* 5: each bit of the 32 bytes flipped in turn, in a file and in inode 4: mount, read, write, delete and both `fsck` work; at most the nanoseconds and the mode change; each flip is seen.
  A trailer of 24 is read. b03 green. c01 again with "never an error of the trailer".
* 6: the root sector cut at each byte from 72 to 120, by a write that errors: the new or the old contents, no doubt that stays, mark at or above every ctime after the mount. A mark
  copied from the other slot is refused. The number of blocks read by step 1 for a commit of 1, 10 and 100 files among 10,000. b01 and b04 green.
* 9: a mark at the last second, one above it, and `u64::MAX`: no date a program cannot read, an error for the change, delete works. b02 green. a09: after `times back` a new file has the clock's date;
  who may not set the clock is refused.
* 10: the bound at the byte, one more moves a row apart, the largest first; `owner`, `grants:*` never move, and one too many of them is refused. A rename to 255 bytes in a full
  record works. 300 pieces, a ring of versions, a full record: nanoseconds are there, and mtime has not moved for an attribute. An old full record from before the step.
* 11: each of the 4,096 modes comes back; a file made with a mode has it; not given = today's answer; after a rename over, a native save, a copy; a native program refused, a Linux one not.

## 10. Room for the times in every inode

**Is it right to end "no room" at the root? Yes.** Every fault that came from it goes with its cause:

| fault | with room always |
| :--- | :--- |
| 2 "now" was cut | nothing is cut; `set_stamps` need not tell the volume's time from a program's |
| 3 an attribute moves mtime | gone, and with it the case SR10902 leaves: a source edited in the second of its output and then given the last attribute |
| 10 the cap over mounts, round-ups that make a day | no round-ups: the cap, the count and rule 4 of R7a go; the day is the plain difference |
| 11 where the room ends | the bound stays, but as the place where a row is stored apart; nobody loses anything there |

The warning by the file's name, `no_room_under` and the terminal line tied to `statfs` go as well.

**The rule.** From the step on every inode of a v6+ volume is written with its 32-byte trailer, also when all of it is 0. The bound for the record without its pieces plus the
meta trailer:

`4096 - 1024 (spill trailer) - 32 (this trailer) - 56 (a ring of versions, stored apart) = 2,984 bytes`

A file under it never runs out, whatever its pieces and versions. When a write would pass it, `write_inode` stores attributes apart, the largest first, as those over 256 bytes are
stored today (`large_attributes`), until it fits. The rule sits in the writer, so a new attribute, a longer name and a file made with attributes are all covered.

**What it costs in attribute room.** A record is 44 bytes, the meta trailer 42 and the name.

| | inline attributes, a name of 10 bytes | a name of 255 |
| :--- | ---: | ---: |
| now, one piece, before the nanoseconds go | 3,952 | 3,707 |
| now, many pieces, before they go | 2,952 | 2,707 |
| then, always | 2,888 | 2,643 |

(The 3.6 KB of R7a is 13 texts of 250 bytes, the last that fits whole.) So 64 bytes less than now for a file in many pieces, about 1 KB less for one of one piece. In all a file can hold more
than now, because a row stored apart takes 40 bytes and its key from the record, whatever its size. Each one costs a block of 4 KB and one read when it is asked for.

**Two things to mind** (READ).
1. *`owner` and `grants:*` must never be stored apart.* The kernel reads them straight from the inline map (`fs/unafs.rs` 7097, 7108, 7169; `vfs.rs` 5729; `sysleaf.rs` 36). An owner
   row it does not find means a public file. So they stay, and older builds find them too. They then have a limit of their own: a grant with a 64-byte principal is 91 bytes, so about 30 grants
   for one file where 40 fit now. One more is refused, as a full record is today.
2. *Other readers of the inline map* must ask `get_attribute`: `handlers/vein/src/vault.rs` (`sender`, `timestamp`, the model's name), `tools/unafs_bench`, `fs/unafs.rs` 1550 to 1563 (`name`, `fc`).
   Until then a short row stored apart is not there for them.

**Is there an inode that cannot spare 32 bytes?** No kind. The smallest file is 86 bytes and its name. Folders, the root and the system inodes 2 to 4 hold no more than files do; their contents
and the version ledger lie in blocks of their own. v3 to v5 inodes have no times and no trailer, and stay as they are.
A single inode can: one made before the step whose record is full of many tiny rows (more than about 100 numbers), which take no less room apart. Only test images can have one. It is still
read and written, its times are cut to the second and that is logged, and `chmod` answers ENOSPC there. No round-up and no cap for it.

**Also cured** (RUN): today a file with 3,777 bytes of record cannot be renamed to a name of 255 bytes ("Inode too large: 4111 bytes"). The writer would move a row instead.

## 11. The mode

The need is written by the builder of the Linux personality: `exec-selfhost` 260b28b64, `docs/dev/evidence/selfhost/MODE-NEED.md`. cargo and git make files read-only and rely on it.

**Today** (READ). An inode stores no mode bit at all, the execute bit neither. `linuxabi/dev.rs:58` makes one up at each `stat`: 0755 for a folder; 0755 for a file whose first bytes are
`\x7fELF` or `#!` and whose name has no source-like ending; 0644 for the rest. `chmod` (`sys2.rs:36`) stores nothing and answers 0 to every mode with the owner's read and write in it, also when `stat`
will show another; EPERM to 0444. The mode given to `open(O_CREAT)` and `mkdir` is dropped.

**The step.** A `u16` at byte 24 of the trailer (section 5). Bits 0 to 11 as Linux has them; bits 12 to 14 are 0; bit 15 = given. All nine permission bits are stored
and shown as they were given: group and other are no copies of the owner's. A program that asks for 0600 must see 0600. Set-uid, set-gid and sticky are stored and shown, and
do nothing here, as nothing runs as another user.

| | bytes |
| :--- | :--- |
| before | no trailer when the nanoseconds are 0, else 24, no mode |
| after | 32 in every inode, the mode in 2 of them |

**What older builds do with it.** 227eb2e6a stops before the trailer and shows today's answers; the bit of section 4 keeps it from writing, so the mode is not lost. An e565 build reads the
nanoseconds and passes over the mode; it cannot write either. A build from before SR154 can write, and drops the trailer of each inode it writes: those files are "not given" again. No build refuses the inode.

**Default modes.**
* A file or folder a Linux program makes: the mode it gave, less its umask. Always stored, also when it is what the guess would say. The note proposes to store it only when it differs; but
  then a file made 0644 would turn to 0755 when an ELF is written into it, which Linux does not do.
* A file a native program makes: not given.
* Every file of an old volume: not given. Not given = today's guess, kept as the fallback. Nothing is converted.
* A save that replaces the contents (`replace_data`, `replace_fresh`) keeps the old file's mode. A rename over a file brings its own, as on Linux. A native copy takes the source's mode along.
* `chmod` is a change of the record: a new ctime, mtime stays. It lands in one commit; so does the mode of a new file with the file.

**What the bits do: Linux's rules, decided by the seat.** `stat` shows the stored bits. On Linux user 0 may write a file of mode 0444, so here too.
* *Who is user 0 today:* every Linux program. `getuid` and `geteuid` answer 0 for all of them (`sys.rs:1457`), and each file is user 0's to them. So today no write bit
  stops any Linux program. That is what cargo and git meet when root runs them on Linux: the bits are true in `stat`, and nothing is refused.
* `execve` and `access(X_OK)`: user 0 also needs one execute bit of the three. A file with a given mode and none of them answers EACCES. Then the guess is not asked.
* *Who is bound:* native programs, whoever's they are, and any Linux program that one day does not run as user 0. Without the owner's write bit, writing to the file by name, emptying it, replacing its contents and opening it for writing
  are refused. The kernel itself is not bound.
* The bits never allow more than the owner row and the grants. Those are asked first, for everyone, user 0 included.
* What stays allowed on a read-only file: `chmod` itself, times, attributes, a rename, a delete, and writing through a descriptor opened before. **The code asks one question for
  all of these today** (READ: `native_write_or_say` with `Want::Modify`, also at each write through an open object). So the mode must be asked beside it, at the four places above, not inside it.
* The volume's verbs are given a person's name and not whether a Linux program asks. That has to be passed along, or the kernel cannot tell the two apart.
* FAT keeps one bit, read-only: 0444 sets it, 0644 clears it, a mode it cannot show is EPERM, as the note says.
