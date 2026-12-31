# Seventh cold read: CURES.md version 6, at 86989309c

Only the text changed since 142e78fca; 7d46954dc adds only tests (both by `git diff --stat`), so the crate is the one of b68d9d88b. "v6:n" = line n. New: `probe7.rs.txt`, `probe7-output.txt`.
RUN = the crate; MODEL = from the text's sentence; READ; PAPER. Nothing booted.

## Verdict

**The step without section 8: build from it as written.** Two corrections of wording (findings 3, 4) change no rule.
**Section 8: buildable, with one word changed:** the mark goes to the clock before EACH batch of replacements, not only the first (finding 1). The time server's rule waits for the owner.
**The switch: buildable** with three sentences (finding 2).

## 1. Report 6, point by point

| point | verdict | the sentence, or what is left |
| :--- | :--- | :--- |
| 1 one bit in an old slot | CLOSED BY THE TEXT (MODEL N1: 0 of 320 lost) | "**but for at most one bit**" (v6:120). Two bits: "not valid", by rule 3, 51,040 of 51,040; the commit is lost, as elsewhere |
| ... and torn slots | still never mistaken (N1) | the 121 cuts with the one bit let pass: 0 over a new slot, 1 over zeros, 8 over `UNAFSHS1`: the same as without. The first byte of the magic alone has four bits |
| `look` against "all 120 bytes" | CLOSED BY THE TEXT | "`look` answers as the next mount would" (v6:124) |
| 2 *torn* fits sound inodes | CLOSED BY THE TEXT (RUN U5: 0 of 25 torn, with rows, versions and 150 pieces) | "known and passed over" (v6:51) |
| 3, 5 the switch | CLOSED but for finding 2 | "an `Int` (1 = on, 0 = off)" (v6:290) |
| 4 the hour | CLOSED for my case (MODEL N3: 10 of 10); finding 1 for the next one | "moves the mark to the clock by rule 2" (v6:236) |
| ... the source edited in it | CLOSED: true, and said | "a build misses the edit" (v6:237). Finding 5 on where |
| ... `OWED` meanwhile | CLOSED | "Only the replacing waits" (v6:237) |
| 6 a condition that is no rule | CLOSED BY THE TEXT | "a condition for SHIPPING and no rule of the program" (v6:286) |
| The window: more is lost | CLOSED BY THE TEXT | "so all modes of the volume are gone" (v6:135), and the mount's line |
| In code, but not: row's check piece | MARKED | "NOT YET in code" (v6:47) |
| ... sealed files with holes | MARKED | "not yet in code, which knows no seal" (v6:55) |
| ... *torn*; `found-<n>-2` | **NOT marked where they stand**: "(in code)" at v6:52, 83, 426, 427; only v6:443 says "built in the commits after this text" | finding 4 |
| ... "every hold has an act" | NOT ADDRESSED: v6:72 still says "in code" | true once `found-<n>-2` is built |

**Can damage hide behind a whole times trailer?** I found no way (RUN U5). On a file with a ring and 150 pieces I made every run of words between the meta trailer and the times trailer zero, the trailer left whole: 275 runs. 9 were called clean; in 3 of them something had changed, and that was a field inside one kept version's own entry, which no build without a seal can see, trailer or not. No lost piece, name or part passed.
The reason: the trailer is LAST, so what is lost before it leaves zeros between the parts and it, and then it does not stand "behind the last part".

## 2. Findings

**1. "Before it replaces the first one" (v6:236) is not often enough (MODEL N5).** The hour is over, the scan has replaced one batch, and THEN the person sees the wrong year and puts it right. The mark is still the low one, the next batches judge by it: 0 of 10 true dates left. With the mark moved to the clock before each batch: 8 of 10. The commit is made anyway. Change "the first one" to "each batch".

**2. The switch, what a lost row does.**
* *Which wins, the lock or the lost row?* The lock: "with bit 33 clear and no mode found this counts as ON" (v6:294). So a row lost after the lock fell does not read as ON, and modes that are there stay. Good. But one state has no answer: bit 33 SET, and no mode found, because the last file with one was deleted. Say: bit set = off, always.
* *Silent.* The line about permissions is said "once at the first start after an update" (v6:297). A row that is lost later turns the keeping of modes off with no word. Say the line at every mount at which the switch is on for want of a row.
* *Before the scan has ended* neither half of line 5 applies: no mode is found YET. A `chmod` then: kept, and the disk is shut, or not? Say: ON until the scan has ended, except that a mode already on an inode is kept.
* *How does it know that "a finished scan has found no mode" (v6:293)?* No new state is needed: `OWED` is not cleared before a found mode has set the bit (v6:134), so it is exactly "`OWED` clear and bit 33 clear". This also covers a mode stored during the scan (its commit sets the bit) and a new volume, on which no scan ever ran. Write it so.
* *How long?* A full disk does not hold it: the scan reads to the end, and the commit that ends it goes through with 0 blocks free (RUN U6, a change of times standing in for it). Two reads an inode here, so by their own reckoning up to an hour for 100,000 files. The person sees only "not yet"; give the count read of the count there is.
* *For the owner to know:* every volume that exists today has no row, so after the update ALL of them keep no file permissions until a person turns the switch off.

**3. An old mark's own magic (MODEL N4).** "One bit costs nothing, in either part, nor in the 40 zeros of an older build's slot" (v6:128). True of zeros. In a `UNAFSHS1` slot 64 of 320 flips cost the commit, those in the magic. Such slots are test images or a visit by such a build: say it, or let one bit pass there too.
And v6:122 "it was never answered as landed" no longer fits v6:124, by which `look` answers "landed" for just that slot. Strike the first.

**4. The marks "in code".** The text is true only after commits that do not exist yet: at 86989309c, and at 7d46954dc, v6:52, 83, 72, 426 and 427 are wrong. A reader of the section does not see row 443. The row of E2 (v6:421) says "anything else is not valid", without the one bit.

**5. "Save again what you changed since" (v6:237): said where?** The text says "the line" and "at once", and names no place. Said at the day-back, it comes before the edits it speaks of; it must come when the clock is put RIGHT, on the screen, not only in the log. A build tool that runs unwatched is not helped, and the text does not claim it. It can be: in that mount the files are known, their ctime lies between the low mark and the mark before the correction. Give their number, and their names in the log.

## 3. The probes at 7d46954dc (RUN: against the unchanged crate, my cut manifest)

| test | now | is it what the text promises? |
| :--- | :--- | :--- |
| `a_whole_times_trailer_is_no_damage` | **green** | my case in substance: a sound volume, called clean. It is not red today, for today's crate READS the trailer; it is a guard that goes red if version 5's rule is built. So "red by design" holds for three of four. The trailers are laid by hand on three plain inodes, none with versions, a spill or rows before it: take one real volume with a fine clock (U5) |
| `a_flipped_magic_is_not_stray` | red | yes: 64 flips, put right, unclean, no hold, whole after |
| `a_lost_file_always_finds_a_name` | red | yes, and goes to `-3` |
| `e14_a_flipped_bit_does_not_lose_the_nanoseconds` | red | yes for the MAGIC. It asks that nanoseconds are read; the new build "does not read either one" (v6:20), so this test must go with the seal |

**Left out, and wrong today:** the rest of the trailer. By the text a trailer that is not whole is *torn*: "nothing is held" (v6:52). RUN U5, all 192 bits: the 32 of the length word make the crate call the inode **damaged**: the file is shut and the repair held. 6 more take a value past 999,999,999: *torn* by the text, clean in the crate. (90 change a value within its range: nobody can see those.) Add these 38 to `e14`.
**Untested, since not built:** the slot's one bit, `look`, the hour, the switch, the row's check piece, sealed holes. `d01_lookup` in `time_faults.rs` fails here (6,773 of 80,000); it does so at c888533f2 too, so it is not of these commits, and may be of my setup.

## 4. What the new lines broke

Nothing that version 5 had right, but for the pair in finding 3 (v6:122 against 124).

**Not done:** the installer; whether it copies the switch's row to the new disk is worth a look.
