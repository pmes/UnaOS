# Sixth cold read: CURES.md version 5, at 142e78fca

Only the text changed since b68d9d88b (`git diff --stat`: one file), so the runs of `probe5-output.txt` still hold for the code. New: `probe6.rs.txt`, `probe6-output.txt`. "v5:n" = line n.
RUN = the crate; MODEL = written from the text's sentence; READ; PAPER. Nothing booted.

## Verdict

**The step without section 8: build from it with named changes**, all small: findings 1, 2, 3 and the wording in 6.
**Section 8: buildable** once finding 4 has its one sentence. The time server's rule waits for the owner.
**The switch: not buildable as its ten lines stand** (finding 5); the idea is sound.

## 1. Report 5

| # | verdict | the sentence, or what is left |
| :--- | :--- | :--- |
| 1 modes with the lock off | CLOSED BY THE TEXT, but for the window it names | "whether the mode is new or was there" (v5:134). The window: section 2 |
| 2 a broken mark passes for an old slot | CLOSED BY THE TEXT (MODEL N1: of my 40 cuts **0** remain) | "bytes 80 to 120 are all 0 or begin with" (v5:120). It brings finding 1 |
| 3 older builds and the row's check | CLOSED in words; the sentence after it cannot be built | finding 6 |
| 4 `BACK` with `OWED` climbs | CLOSED BY THE TEXT (MODEL N2: 0.00 days, with a sure clock and without) | "then the scan raises nothing" (v5:150) |
| 5 the floor believes a false date | CLOSED BY THE TEXT for a `sure` clock (MODEL N2: both changes in 2026) | "One function" (v5:150). With a battery clock the volume goes to 2099, the order holds, no edit is missed: said at v5:159 |
| 6 a clock ten years low | ANSWERED DIFFERENTLY, **not sound as written** | finding 4 |
| 7 stray bytes that are read | WORDS ONLY in code; the text brings finding 2 | v5:51 |
| 8 a hold without an act | CLOSED BY THE TEXT; not in code | v5:83 |
| The snapshot, last sector lost | CLOSED for newer ones, ACCEPTED for older, sound | "not older than the generation in the mark" (v5:43). READ: a snapshot carries the generation of the root it keeps (`fs.rs`, `snapshot_create`), so the comparison is exact, also for the commit that sets `ALLSEALED` |

## 2. The window that is left open (their point 1)

It needs three systems: one from before SR154 wrote, and one of SR154 to today writes before the new one has found the first mode. While the new one runs nobody else writes, so it closes in the first seconds if modes are common, and after one read of every inode if they are rare. It stays open if the new system is not started in between, or is shut down before.
**What can be lost is more than the text says.** "What it writes loses its mode" (v5:135) is the least. A `--repair` by today's code lays EVERY sealed inode down without its seal: all modes of the volume (RUN T6, 15 of 15). Say so.
**Is it said?** "The mount says that an older system has written" (v5:159). Not that permissions may be gone. Add that half-sentence.

## 3. Findings

**1. One flipped bit in an old slot now costs a commit, and a new volume its mount (MODEL N1).** Old slots have 40 zero bytes that nobody read. By rule 2 any bit there makes the slot "not valid": 320 of 320. The volume falls back a commit; after a format only one slot is written (RUN U4), so such a volume does not mount at all. Version 4 took such a slot, and "One bit costs nothing, in either part" (v5:128) is now false for it. *Rule:* one bit in the 40 is let pass as zero. Then 0 of 320, and no torn cut more gets through.
*Every older writer* (READ): `root.rs` has seven states in the history I can see, with two bodies of `write_slot`; both lay the whole 512 bytes from a zeroed sector. The claim is right. Two small corrections: over a `UNAFSHS1` slot 8 cuts leave the new record without its mark, not 1 (harmless, as they say); and an old build's slot torn over a new one is, at 40 cuts, whole for the OLD build and not valid for us: a commit it went on from can be dropped. Only if a sector tears; one line.
*And:* "it answers as the next mount does" (v5:122) stands beside "`look` compares all 120 bytes" (v5:124). For those cuts the first is yes and the second no. Strike the second.

**2. *Torn* makes every volume of today unclean (RUN U1, PAPER).** By v5:51 "two or more bytes that are not 0 in the 24 behind the last part" are damage of that kind. The new build does not read `UNAFSNS1` (v5:20), and that trailer is just such 24 bytes: 24 of 24 inodes of a sound volume. A visit by such a build is allowed (its slot is recognised, v5:120), so after it the dry run is not clean, and the installer goes by that. *Rule:* a whole `UNAFSNS1` trailer is known and skipped.

**3. Rule 1 for the bit and the switch contradict each other (PAPER).** Below, 5(c).

**4. The hour (MODEL N3).** The clock is right: "running time in this mount" (v5:236) is not the wrong clock. A shutdown inside it begins it anew, and that is stated. Three faults:
(a) The bit judges by the MARK, and only a change moves the mark. Year typed ten low, one change, put right after five minutes, then no change on that volume (a second disk, a stick): at the end of the hour the scan replaces all true dates, 0 of 10 left. *Rule:* before it replaces the first one, the scan moves the mark to the clock by rule 2. Then 10 of 10.
(b) "Builds stay right, for they go by mtimes" is wrong. A source edited in that hour gets an mtime ten years below its output, and keeps it after the correction: missed. "Costs only the dates of files written meanwhile" must add: what was edited in that time must be saved again.
(c) A machine that never runs an hour never clears `BACK`. Harmless for order, but the text should say that sealing and reading go on meanwhile, or `OWED` never ends there.

**5. The switch.** What an ON volume loses: modes only; seals, nanoseconds and mark stay, until an old system writes. Linux programs run: `chmod` and `O_CREAT` answer, the guess decides what may be executed. Too late is refused: "only while bit 33 is clear" (v5:291). No words for the person are given; add them. To mend:
(a) **There is no `Bool`** (RUN U3, READ `inode.rs:108`): the five types are Int, Float, String, Blob, Vector. A new type on the TOP folder makes its record unreadable to every build of today: `ls` and `create` fail, the volume is called damaged: the opposite of the switch's purpose. As an `Int` line 9 holds: kept through changes, a repair, growing (RUN U2).
(b) Top folder made anew: the row is gone (U2), which reads as OFF, and the next mode shuts the disk. Unreadable or lost must count as on until a person says so.
(c) After a visit from before SR154 the bit is clear while modes ARE there. Line 4 then lets a person turn it on; "the scan sets it too when it only READS one" (v5:134) shuts the disk at once. Line 6 has the same gap: "at the first start after an update it is on", also if the bit is set already? *Rule:* it can be on only when a finished scan found no mode.

**6. A condition that cannot be a rule.** "Until it does, no seal and no such piece is written on a volume whose bit is clear" (v5:284). No build can know which others are installed. Taken as a rule of the program it undoes section 4 ("A new seal is written on every inode that has room") for every volume without modes. It is a condition for shipping: say "the new build is not shipped before".
And v5:277 says that such a build does "nothing" to the volume: while the bit is clear its repair strips all seals (T6).

## 4. Said to be in code, and not in code at 142e78fca

| v5 | what | shown |
| :--- | :--- | :--- |
| 51 to 52, 424 | *torn*: not clean, written whole | theirs, named. RUN T5: a flipped bit in either magic is clean |
| 83, 425 | `found-<n>-2` | RUN T1: the repair ends with "File already exists". `fs.rs:3702` has one name. **Not named by them** |
| 72 | "Every hold has an act that ends it" | but for that one |
| 45 with 47 | the last piece of length 0 is excepted | RUN S4: called damaged. (v5:179 says it rightly) |
| 55 | a sealed file with a hole is not in doubt | the code knows no seal; only the first half is in code |

The other places that say so (v5:57, 93, 94, 166, 180, 218, 403, 404) agree with what I ran or read.

## 5. What the new lines broke

Findings 1 and 2, and the pair `look` "this same function" against "compares all 120 bytes". The rest of version 4 stands. "The scan first looks for modes, in one pass that only reads" makes two reads of each inode on a volume without modes; "a read an inode" (v5:157) is then half the cost.

**Tried and could not break:** the generation in the mark; the bit after a repair, a rename, a given-up change; the order of `OWED` and the bit; `BACK` with a clock that is put right and one change after it (all but the file written: 9 of 10).
**Not done:** `linuxabi/dev.rs` (the guess) is outside my paths. A build older than the history of `root.rs` I can see.
