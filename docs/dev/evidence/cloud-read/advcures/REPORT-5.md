# Fifth cold read: CURES.md version 4, at b68d9d88b

Read by sha: `CURES.md` whole ("v4:n" = its line n); the unafs crate and the kernel's `fs/`, their diff since c888533f2; `linuxabi/meta.rs` (unchanged since). Nothing else of that branch.
v4 still quotes another reader (lines 4, 9, 242, rows F1 to F8) and an install probe of its authors (66 to 68); I judge the design's own sentences.

**RUN** = shown against the crate at b68d9d88b, sources unchanged. **MODEL** = a rule without code yet, written from its sentence. **READ** = read in code. **PAPER** = follows from the text.
Probe `probe5.rs.txt`, output `probe5-output.txt` (S and T: runs; M2 to M4: models). Nothing booted; the kernel was read, not compiled.

## Verdict

**The step without section 8: build from it with named changes.** Three:
1. Bit 33 is set whenever a mode is ON the volume, not only when one is stored (finding 1).
2. With the bit clear, a slot whose mark is broken is told apart from a slot an old build wrote (finding 2). One rule, no cost; it removes the price that section 4 names.
3. The conditions for older builds name the row's check too (finding 3).

**Section 8: now buildable, with two sentences added.** `BACK` cures D1 (MODEL M3: eight changes all in 2026, also after half a scan and a restart). Add: while `BACK` stands the scan raises no mark (finding 4); rule 3 has the scan's bound (finding 5). The server's rule is sound as written, for the answer that a person is asked.

**The code since c888533f2: good.** Of 340 sound volumes and 2,143 power cuts none was called damaged or unclean.

## 1. Report 4, one by one

| # | verdict | the sentence, or what is left |
| :--- | :--- | :--- |
| 1 a volume brought back goes forward; A1, B1 | CLOSED BY THE TEXT, but for finding 4 | "it raises no mark, it is no floor for rule 3" (v4:230) |
| 2 the rule lasts one answer | CLOSED BY THE TEXT | "never with a clock that an earlier answer moved" (v4:236) |
| 3 a folder that reads empty | CLOSED IN CODE (RUN T1, S9) | section 3 below |
| 4 `utimensat` far ahead | CLOSED IN CODE (RUN S5, S11, T4) | 79 times in 1,200 before, 0 now |
| its floor asks only the root folder | words, not yet code | "takes "now" inside its own change, from the changed file" (v4:221); `meta.rs:106` still calls `stamp()`, and v4 says so |
| 5 a row's check is damage | CLOSED BY THE TEXT | "but the LAST piece of a row stored apart" (v4:47). For older builds not: finding 3 |
| 6 ways out | CLOSED IN CODE (RUN) | folder accepted, forget by number, inode 4 damaged: mounts. One left: finding 8 |
| 7 an older block | ACCEPTED, said | "neither the seal nor any rule here sees it" (v4:58) |
| 8 `OWED` need not end | CLOSED BY THE TEXT | "The reading goes on to the end" (v4:149) |
| 9 a dropped seal takes the mode | CLOSED BY THE TEXT | "never written without its seal" (v4:172). The sentence before it, "there the inode loses its seal instead", holds only for inodes without a mode |
| 10 left over | CLOSED | new leftover: "once in the life of a volume" (v4:153) is no longer so (section 2) |
| "damaged" in text and code | ONE NOW | v4:46 to 53 has the two signs I missed (v4:48), and `stray`. Left out: an inode of v6 on with neither parent nor ctime is in doubt while blocks have no owner (`fsck.rs`, `bare`) |
| B2, C5 the lost last sector | ACCEPTED for the scan | as before; the scan now ends |
| Sealed inode only in a snapshot, last sector lost | NOT ADDRESSED | reads as old, a restore gives a 0444 file back writable (PAPER) |

## 2. Sections 4 and 10: when can an older system write?

**In my words.** It can write from the first start of the new system until a commit stores the first given mode. Each such visit leaves whole seconds, inodes without seals, and a slot without a mark; the new system then reads every ctime again. From the first mode on, systems from SR154 to today only read. Those from before SR154 write always, and take the bit away.
The lock then lasts: a commit carries the flags on (`fs.rs:2869`), a repair is such a commit, a `reload` reads them again (6640), and no snapshot holds them, so a restore from one taken before the lock does not undo it (READ). Only a format or an image of the whole disk goes back, also when the last file with a mode is gone.

**Does an old visit corrupt the mark?** No. It writes the whole sector with zeros (`root.rs`, `write_slot`), so the mark is gone, never stale. A stale mark would need an old commit that keeps it; I found none.

**How is a lost mark read again?** By the scan: one read an inode, no block needed on a full disk but for the commit. Until it ends the floor is the clock, the file, its folder, the root folder. With a right clock and a volume that is not ahead nothing is missed. **To and fro** (MODEL M3): each visit costs a whole scan, "some minutes to half an hour" for 100,000 files, not once in a life;
and with a volume 3 h ahead of a right battery clock, source and output in two folders, the edit was missed in 5 of 5 rounds before the scan ended. That is sequence 2, accepted, but now once per visit.

**Is the moment told, and can it be avoided?** "The screen says it once, before" (v4:279). It is told and not asked, and nobody can say no: `open(O_CREAT)` and `mkdir` of ANY Linux program give a mode "always" (v4:185), so a script at start or an install does it with nobody at the screen. The text's list leaves out one everyday act: unpacking an archive with `una:mode` (v4:202), which is how a program made on Linux terms arrives.
A native save never locks a volume by itself. *For the owner:* one switch, "keep this disk writable for older systems": `chmod` answers as on v3 to v6, and `O_CREAT` stores no mode. Set by default at the first start after an update, turned off by the person. Without it "the way back" is a matter of minutes on a machine that builds.

## 3. The new checks, run

**Damage** (T1). A folder of 60 files on v3, v5, v6, v7: each used sector of its list, and all of it, made 0, 0xFF or random, 108 cases: none clean, none listed wrong without an error; after `--accept` all 60 files back in 108 of 108. Count halved; size one less, one more, 8, 0, 4096, with and without the last piece cut to it: all found.
A child whose record names the top folder, a folder that is gone, a file, itself, or another name: found, put right by the repair. The top folder's list or size zero: found; 20 of 20 names back.

**False alarm** (T2, T3, S8). Each volume: dry run, repair, dry run.

| shape | volumes | unclean |
| :--- | ---: | ---: |
| random use (folders moved and removed, versions, snapshots, four kinds of clock), v3 to v7; mounted again; grown; used again | 240 | 0 |
| filled to the last block, then used, v5 and v7 | 24 | 0 |
| lists of 4,095 to 4,097, 8,191 to 8,193 and 12,288 bytes, all 21 hit exactly; then one entry less | 42 | 0 |
| one folder of 4,000 with 800 small ones; a third deleted | 4 | 0 |
| random use with versions and snapshots (S8) | 30 | 0 |
| power cut at every third write, writes since the last flush kept or lost by chance, v5 to v7 | 2,143 | 0, all mount |

**`utimensat`** (T4), 73 years ahead of a battery clock: touch; again in the same second; on a folder; mtime equal to the mark; mtime 1970; after a create; inside a staged change; after its commit; two times asked and the first used: always later than the last, never above the mark. *Another volume* (READ): `set_times` takes only an object of the native volume and answers EPERM for any other (`meta.rs`, `ObjKey::Native`). No time crosses.

## 4. Findings, by weight

**1. Modes on a volume whose lock is off (PAPER).** The bit "is set by the first commit that stores a given mode, and never cleared again" (v4:130). But a system from before SR154 "writes, and unlocks it" (v4:271). When the new system comes back, the modes are still in the seals, and nothing is stored NEW: the bit stays clear. A system of SR154 to today may then write, and drops them.
A repair by the code of today strips every seal of the volume in one go: RUN T6, 15 of 15, and it says clean. So "No mode is lost, for there is none" (v4:142) is false there, and a 0444 file becomes "writable, unseen" (v4:276), which is the very reason for the bit. *Rule:* the scan, and any commit that writes an inode with a given mode, sets the bit; `OWED` is not cleared before.

**2. With the bit clear, a broken mark passes for an old build's slot (MODEL M4).** A new slot over an old one, cut at 121 places: with the bit set never a mix, as v4:122 says. With it clear, 40 of the cuts give the NEW record without its mark. So: a commit "never answered as landed" (v4:123) is taken after all; `Doubt::look`, which "compares all 120 bytes" (v4:120), says no and the next mount says yes, against the test of v4:330; and a `BACK` in it is lost.
"It is said" (v4:155) and "lost, and said" (v4:142) cannot be kept, for nothing tells which of the two happened.
*Rule:* an old build leaves zeros there (or today's `UNAFSHS1`). So with the bit clear a slot without a whole mark is an old build's ONLY if bytes 80 to 120 are all 0 or begin with that magic; else it is not valid, as with the bit set. Then 0 of 121 over a new slot; 1 over an old build's slot. The price named in section 4 is gone, and the sentence in section 1, rule 2 can lose its bracket.

**3. The second condition for older builds is missing (RUN S4, T6).** Section 10 says that a build with SR10912 "must know the magic at 4056 before one is installed anywhere" (v4:279). True: under b68d9d88b every write to a sealed file is refused as damaged, and after one delete 9 inodes are called damaged. But such a build also calls a row with a check damaged, holds the repair, and `--accept` drops the row (S4).
Until now the lock hid this. *Add:* it must know the check's piece as well. And the table's row for that build says "read-only; calls every inode with a seal unread" (v4:273): so only after the lock.

**4. `BACK` with `OWED` climbs a ladder (MODEL M3).** False is what lies "86,400 s or more past the mark" (v4:230); anything nearer still "raises the mark if it is above it" (v4:146). A clock ran ten days ahead for ten days, a person puts it right, `OWED` stands (after an old visit, say), then a restart with a battery clock. A file every six hours: each raises the mark a little, the next is again less than a day past it: the mark ends 10.75 days ahead. With a `sure` clock 1.00; without `OWED` 0.
*Rule:* while `BACK` stands the scan raises no mark. Every true ctime was given before the mark went back to a right clock.

**5. Rule 3 believes a date that the scan passes over (MODEL M3).** The scan ignores a ctime "more than 86,400 s past a `sure` clock" (v4:146); the floor takes every ctime "below 2100" (v4:211) of file, folder and root. An old system with a clock in 2099 wrote one file. Back in the new one, clock right and `sure`: the first change in that folder, the output of a build, is dated 2099; rule 1 then takes the mark back, and the edit a minute later is 2026: missed.
*Rule:* one function says "false date" for both. And dates that were passed over stay on the disk with `ALLSEALED` and no `BACK`: the next `OWED` under a battery clock takes them. The line in the log should name `times back`.

**6. A clock set ten years too low still rewrites every true ctime (MODEL M3).** v4:146 gives this as the reason why the clock does not judge. But rule 1 sets `BACK` at the first change, all true dates are then a day or more past the mark, and the scan replaces them: 0 of 12 left. mtimes stay, builds are safe; a backup by ctime takes everything again. "A person's own typing error" is named as not caught (v4:237), not this price. Either say it, or let the scan wait until `BACK` is, say, an hour old.

**7. "Bytes no reader uses" holds two that are read (RUN T5).** Section 5.

**8. One hold without an act (RUN T1).** A nameless file whose name is taken, and `found-<n>` too: the repair ends with an error each time; `--forget-inode` says that nothing is wrong with it, `--accept` fails. v4:89 has only one other name. Rare; `found-<n>-2` cures it. The way out today is to rename the file that sits there.

## 5. Stray bytes: which, and are they read by nobody?

`owner_lost` (`inode.rs:235` to 242), and `near` (`inode.rs:520`, 547): (a) one byte that is not 0, 24 or more behind the last part; (b) any in the first 24 behind it; (c) two or more far ones when nothing is missing (`inode.rs:550`, and the walk); (d) the meta trailer's magic with ONE bit flipped.
* (a) and (c): read by nobody. Right.
* **(d) is read, by every build before this one.** They find no trailer: no name, no parent, no times. The check says clean, and "bytes changed where nothing is stored", which is false. It should be "put right, will be written", and not clean, as v4:93 has it for a mended block.
* **(b) hides lost times.** One flipped bit in the magic of today's times trailer: all 64 such flips, in each of five inodes, clean, and three nanoseconds gone, so an edit can look older than its output. The seal ends this; until then "nothing is lost" is untrue there.
* **Tomorrow.** The bytes the text plans to use are 4056 to 4096 and 80 to 120 of the slot. A stray bit there cannot become a flag: both lie under a magic and a check, and every write lays the whole block or sector fresh. The spare bytes "are not for later use" (v4:255). Safe, as long as that sentence is kept. Not looked at by `fsck` at all: bytes 112 to 512 of a slot.

## 6. The nine sequences

| # | after version 4 |
| :--- | :--- |
| 1 two changes in a second | closed on v7; accepted, said, on v3 to v6. Under an older system in the window: as that system does it |
| 2 clock behind in the scan | as before for an output elsewhere, **now once per visit of an old system** |
| 3 two volumes; 7 an old mtime | accepted, said |
| 4 2099 set after a day-back | accepted; rule 1 now gives the same message |
| 5 an old over-full source | accepted, named |
| 6 microseconds, floats | closed in the text; the code still steps 1 ns |
| 8 a volume that went back, being scanned | closed by `BACK`, but for finding 4 |
| 9 `utimensat` far ahead | closed in code |
| **new: 10** | finding 5: an old visit with a clock far ahead, then a right one |

## 7. Tried and could not break

* The new checks: section 3. My 23 cases again: nothing freed, 22 named, the 23rd mended. 346 blocks of garbage: no file's block freed.
* A stale mark after an old visit; an old commit that fails half-way (its blocks hang on no root); the lock after a repair, a reload, a given-up change, a lost newest slot (the older slot then holds no mode either).
* `BACK`: cut anywhere; a clock that then runs forward; no clock; a ctime less than a day ahead without `OWED`.
* The server's rule: a second forged answer, a stick from 2099, an answer from before the mark. No battery and a wrong first answer stays, and is said.
* A row's check under a build that writes: frees by length, so no block is lost (probe 3, R9).

## Not done

Nothing booted. Which builds are installed anywhere I cannot see; section 10's first condition rests on it. The host tool and the installer were not read. `migrate_into` was not run; `grow` was. Power cuts were made on a RAM disk that writes sectors whole; the torn slot is a model.
