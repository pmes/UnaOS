# Fourth cold read: CURES.md version 3, at c888533f2

Read by sha: `CURES.md` whole ("v3:n" = its line n); the unafs crate and its diff since c14c138ce; the kernel's `fs/` diff; `linuxabi/meta.rs`. Nothing else of that branch.
**What I could not avoid seeing:** v3 quotes another reader (lines 4, 9, 205, rows F1 to F8 at 263 to 270) and an install probe of its authors (55 to 57). I judge the design's sentences, not those.

**RUN** = shown against the crate at c888533f2, sources unchanged. **MODEL** = a rule without code yet, written in the probe from its sentence. **READ** = read in code. **PAPER** = follows from the text.
Probe `probe4.rs.txt`, output `probe4-output.txt` (S1 to S12, M1, M2). Nothing booted; the kernel's code was read, not compiled.

## Verdict: build from it with named changes

Sections 2 to 6 can be built once changes 2 to 5 are in the text. **Section 8, and the parts of 4 and 7 that serve it, not yet:** as written, a volume brought back goes forward again (finding 1).
1. A sign on the disk that says "this volume went back", in place of `OWED` for that purpose.
2. The time server's rule must not make a clock sure at the second answer (finding 2).
3. The contents of a folder need a check, or `fsck` a rule against files that no folder names (finding 3).
4. Rule 2 of section 2 must except the check's piece of section 5, and the new code must know it (finding 5).
5. A way out for what no name reaches: `forget` by number, and repair without a mount for inode 4 (finding 6).
6. In code, today: `utimensat` on a volume far ahead (finding 4).

## 1. What was open, against version 3

| # | verdict | the closing sentence, or what is left |
| :--- | :--- | :--- |
| A1, B1 brought back, sent forward | **WORDS ONLY** | "no ctime is left that says otherwise" (v3:198). False until the scan is over, and `times back` itself can leave some: finding 1 |
| A2 a bad ctime becomes the mark | CLOSED for a volume with a mark | "ctime cannot be set" (v3:190). In the scan still bounded only by 2100 when the clock is not sure: finding 1 |
| A7 bad seconds sealed | CLOSED, honestly | "It does not say that what was in the old form before was right: nobody can" (v3:50) |
| A9 a repair frees live blocks | CLOSED for damage inside a block (RUN) | section 2 below. Not for an older block of the same inode (finding 7), nor for a folder's contents (finding 3) |
| B2 the mode lost with the trailer | CLOSED when ALLSEALED; else ACCEPTED | "Accepted for the length of one scan" (v3:310). That length can be for ever: finding 8 |
| B4 31 to 41 grants | CLOSED | "in a save over a file that is the OLD file of that name" (v3:137) |
| B11 `name` and `fc` | CLOSED | "never go apart, `name` up to 765 bytes" (v3:131) |
| C2 snapshots under ALLSEALED | CLOSED | "Its inodes in the old form stay in the old form, whatever the bit says" (v3:63). Drop with a damaged inode: RUN, good (S9) |
| C3 writes before adoption | CLOSED on v7 | "Every commit of the new build on a v7 volume writes the bit and a mark" (v3:103) |
| C4 who may delete, whose is the new one | ANSWERED DIFFERENTLY, sound | "There is no save over a damaged file, for anyone" (v3:59). But the test list still says "Delete, save over, then repair: clean" (v3:289) |
| C5 the lost last sector | CLOSED on ALLSEALED, live tree | "only if its parts END PAST byte 4056" (v3:43). Left: during `OWED`, and a sealed inode only a snapshot holds: it reads as old, and a restore gives the 0444 file back writable (PAPER) |
| C6 grants refused and allowed | CLOSED | as B4; one leftover, finding 9 |
| No epoch, break 1: the scan with a battery clock | **WORDS ONLY** | "finds nothing ahead" (v3:198): MODEL shows it finds 2099 (finding 1) |
| No epoch, break 2: a set mtime | CLOSED in the text | "closed by asking ctimes only" (v3:198). The code still takes both, and v3:312 says so |
| Three rules that take a sure clock for right | ANSWERED DIFFERENTLY, **not sound** | the rule moved to the clock (v3:200), and it fails at the second answer: finding 2 |
| `utimensat` asks only the root folder | **NOT ADDRESSED** | rule 3 names "the changed file, its folder and the root folder" (v3:181); no word that `meta.rs:106` calls `stamp()`. RUN (S6): a file of T+5000 is given T+0. `stamp_of` (`fs.rs:2214`) is there for it, and unused |
| The seven sequences | section 5 below | |

## 2. "Damaged" without a seal: text and code

**The code holds.** My 23 cases (S12): before, 4 freed 21 live blocks each; now 22 are named damaged, nothing is freed. The 23rd (40 pieces, sector 2) lost only its nanoseconds, and is mended.
More (S1): files with and without holes, a file only a snapshot holds, one shared with a snapshot, a folder, inodes 1 to 4; each sector and the whole block made 0, 0xFF or random: 346 blocks, **no block of a file freed, none called clean by the dry run.** The way out works (S10: accept, then 3 blocks freed). 30 sound volumes after 4,500 random operations: none held by mistake (S8).

**The text would be built differently from the code** (READ, RUN):
* Two or more stray bytes are "damaged" by v3:46. In the code they are only `stray` and are written over, when nothing is missing on the volume: of my 0xFF sectors 56 came out clean after a repair. The code is right; by the text one bad sector of empty space closes the file.
* The code also calls damaged, and the text does not list: two inodes that name one block; a block named but counted too low; a kind that differs from the folder's entry; fewer versions than the ledger says; a row apart that does not decode. Without the first two, a repair built from the text frees too much.
* v3:48 "every file with a hole, or an end" is in doubt while a block has no owner. Deleting a damaged file always makes such blocks. So with 3 sound sparse files on the volume the repair after the delete writes nothing and now calls THOSE damaged (S3); all three must be accepted in one command (S10). By the text only files WITHOUT a seal can be meant (v3:42): say it, for it is the cure.

## 3. Findings, by weight

**1. A volume that was brought back goes forward again (MODEL M1).** Rule 1 "takes the mark back at once and sets `OWED`" (v3:196). While `OWED` stands, a time is past the ctimes "of the changed file, its folder and the root folder", "before rule 2 as well" (v3:181).
Those are still 2099, which is below 2100. So the change after the first gets 2099 and rule 1 takes it back again: eight changes, a second apart, are dated 2026, 2099, 2026, 2099, ... until the scan has passed. A build in that time sees its order turned over at every step.
Then: half scanned, restart, battery clock (right, but not `sure`): the scan's bound "more than 86,400 s past a `sure` clock" (v3:115) does not apply, the remaining 2099 ctimes raise the mark, and the volume is in 2099 for good. That is A1.
`times back` changes 256 at a time and moves the mark LAST (v3:196). A log writing in between gets the old mark: its file and folder keep 2099 (2 of 12 in the model). It is not `OWED` then, so nothing looks for them; harmless until a visit from before SR154 or any later `OWED`.
And v3:97 says of the same volume "many files have a ctime above the mark, and that is right".
*The cure, for both roads:* a bit 2 `BACK` in the mark's word, set in the SAME commit that moves the mark. While it stands, a ctime past the mark by a day or more is false under ANY clock, is rewritten, and is no floor; `ALLSEALED` stays set, so C5 does not open again. `times back` is then: mark and bit in one commit, and the scan does the rest.

**2. The time server's rule lasts for one answer (MODEL M2).** "Another answer may move the clock shown, but is not `sure`" (v3:200), and an answer is `sure` if it lies "less than 86,400 s from the running clock" (v3:200). After the first wrong answer the running clock IS the wrong one, so the next answer from the same server is `sure`. Then rule 1 takes volumes back, unasked.
Forward it is worse: rule 2 of section 7 does not ask for `sure`. One forged answer of 2099 moves the clock shown, and the next change moves every volume. This flaw was in my own three lines; I missed it.
*Smallest cure:* an answer that is not `sure` moves nothing that a file system reads, when a clock runs; it is kept beside it until a second source, or the person. The comparison is with the last `sure` or battery time, never with an unsure answer. With no clock running, it is taken, not `sure`.

*Under both answers of the owner:*

| | a person is asked | it is only logged |
| :--- | :--- | :--- |
| while waiting | with the cure, nothing moves. Without it the volumes go forward BEFORE the person answers | does not arise |
| rule 1 (day-back) | holds; and the person can be shown the warning of `times back` (v3:194) | works, but takes every volume back without the question that `times back` must ask for the same act. Both cannot be right: say why |
| rules 2, 3, the end, the scan | hold | hold for a right server. A server ten years low rewrites every true ctime in the scan (M1: 0 of 12 left): the scan needs `BACK`, not `sure` |
| headless, battery wrong by more than a day | nobody answers: false dates for ever, order kept. Acceptable, if it is said | cured by itself |
| first start, no clock, nobody there | the first answer is `sure` if it is not before the marks. Wrong and low: refused. Wrong and ahead: "Not caught" (v3:201), and every RIGHT answer afterwards is refused | the same start, but later answers mend it |
| no clock, and a stick from 2099 is in | "not before the latest mark of any mounted volume" (v3:200): one stick makes the right answer unsure for the whole machine | the same |

So each answer needs one more sentence. Asked: what a machine without a person does (keep order, say it at every start). Logged: that files made in the wrong time will look newer. And only the volume the system runs from should vote, not a stick. A person's typing error does the same as a server's: ten years low is `sure` at once.

**3. A folder whose contents read as zeros is "empty" and clean (RUN S9, S10).** Section 2 checks the record; the names are in a block of contents, which nothing checks. A folder of 60 files, the first 512 bytes of its contents zero: `ls` 0 entries, the dry run clean, `--repair` clean, `rmdir` ok, 60 files without a name. Eight zero bytes are a list of length 0, and the 3,650 bytes behind it are not looked at.
v3:47 has only one direction (a name without an inode). "Only comparing the copy with its source does" (v3:57) is not so for a folder: its files' trailers name it as parent.
*Rules:* a folder's list must end where its size ends; an inode that names a parent which does not name it is damage, and the folder is made anew by v3:61. This is the installer's road.

**4. `utimensat` on a volume a day or more ahead of a battery clock gives two changes one time (RUN S5; code of today).** `meta.rs:106` takes `stamp()`, then `set_stamps()` opens a change; the gate calls `drop_unlanded` (`fs.rs:1975`, `2242`), which takes the time just given for one of a change that was given up. The ctime lands, the mark on the disk stays below it, and the next edit gets the SAME time: `touch` of the output, then an edit of the source: equal, the edit is missed.
79 times in a run of 1,200 random operations (S11). It also logs "was given up", which is false. *Cure:* take the time inside the change (by `stamp_of`), or tell the gate that it is in use, as line 7608 does for `before`.

**5. A row with a check is damage by section 2 (RUN S4).** v3:143 ends its list with a piece of length 0; v3:46 calls an unsealed inode damaged when "one has length 0". The code at this sha does so: the inode is damaged, no repair runs, and `--accept` drops the row. An over-full file of the old form (v3:139) may have such rows. "Every build reads and frees such a row as before" holds for reading. v3:144 still describes the older `fsck.rs`.

**6. Ways out that do not open.** (a) *A damaged file whose name is also gone* (RUN S2; what the folder made anew leaves, v3:61): it cannot be accepted (does not parse) nor forgotten (needs a name). Repair is shut for the life of the volume. (b) *Inode 4* "is made empty" by the repair (v3:62), but the volume does not mount (RUN S9). (c) *The folder made anew* today: accept, forget and `rmdir` all fail (S2): "New" is true.
(d) Not stated for it: "a repair then writes nothing" (v3:54) against "the repair makes it anew"; two children of one name; children in the old form of v3 to v6, without a trailer; a root owned by the kernel on a STICK, which was public and is now shut to all. Open to too many it never is.

**7. An older block of the same inode (RUN S1, unsealed; PAPER, sealed).** A write the drive loses can leave an older copy in the block. It parses, its check fits. Whole block: the repair freed 50 and 152 live blocks and said clean. One sector of a file of 400 pieces: size halved, clean. Rare (in 100 writes the inode never met its own old block, S10), and the seal cannot see it. "A seal says that the block is as it was written" (v3:50) should say so.

**8. `OWED` need not end (PAPER).** The scan stops when "less than a tenth of the volume is free" (v3:118). Then never `ALLSEALED`: C5 stays open, and `times back` answers "not yet" for ever (v3:199). It should read the ctimes all the same; only the sealing needs room. Every day-back clears `ALLSEALED` too ("never both", v3:82).

**9. A seal that is dropped takes the mode with it (PAPER, narrow).** "One that had a seal keeps it" (v3:103) against "there the inode loses its seal instead" (v3:141). A file with 31 to 41 grants, sealed, 0444 or 0755, that then breaks into pieces: no 40 bytes, mode gone without a word. *Rule:* an inode with a given mode is never written without its seal; ENOSPC, as `chmod` answers (v3:155).

**10. Left over.** Row A4 "old form until the scan has ended", A8 "one boolean", A2 "only when a volume is adopted" (v3:246 to 252) are version 2. v3:97 "No commit reads a ctime to find the mark" against v3:180. "In code, does this" (v3:184) is so for a day or more only (S6: 80,000 s ahead stays; the text says it).
To put to the owner with the time question: the FIRST commit shuts the volume to every system installed today (v3:239), so one start of the new build cannot be undone by starting the old one.

## 4. The gate before every write

* It cannot refuse: `drop_unlanded` returns nothing. RUN S11, 1,200 operations on volumes 73 years ahead: create, write, truncate, rename, delete, snapshot, drop, repair: 0 refused. First write of a fresh volume, a repair's own commits: good. The mark it checks is not one it blocks.
* It costs a comparison; the clock is looked at only when a time was given and not landed. S7: one look a write in all, as the time itself needs.
* It does what it is for (S6): a change under a clock at 2099 given up, the next file has today's date. What it gets wrong is finding 4.

## 5. The seven sequences

| # | now |
| :--- | :--- |
| 1 two changes in a second before adoption | closed on v7; accepted on v3 to v6, and said |
| 2 clock behind during the scan | closed for the file and its folder; accepted for the rest, and said |
| 3 two volumes, or FAT | accepted, and said |
| 4 2099 set after a day-back | accepted. The message (v3:197) reaches who types `times back`; **rule 1 does the same with no message to a person** |
| 5 an old over-full source | accepted; now named in the log |
| 6 microseconds, floats | closed in the text; the code still steps 1 ns |
| 7 an old mtime | accepted, as on every system |
| **new: 8** | finding 1: a build while a volume that went back is scanned |
| **new: 9** | finding 4: `utimensat` far ahead; code of today |

## 6. Tried and could not break

* Every sector and whole block, three kinds of garbage, fifteen shapes: section 2. Marking a sound volume as damaged: S8.
* Rule 1 of section 2: a sealed inode's parts end at 4056 or before, and zeroing its last sector cannot make them longer. An over-full one always ends past it. No state fits both.
* Delete of a damaged inode a snapshot shares, drop of that snapshot, then repair: clean (S9). Deleting frees nothing else.
* First commit adopts: cut anywhere it is the old slot or the new. No half state found.
* The rule "administrator only": no road by which a private file becomes readable, also not through a folder made anew.
* A step of 1,000 ns: at a volume's end it is pinned like any other.

## Not done

Nothing booted. The host tool's `fsck` words and the installer were not read (outside my paths); I called the crate's functions. The kernel's callers of `stamp()` other than `meta.rs` were not listed. S1's older blocks were laid down by hand, not by a drive.
