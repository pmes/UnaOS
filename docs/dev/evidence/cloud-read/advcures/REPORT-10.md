# Tenth read: the entry guard, version M

**FALSE REFUSALS ON SOUND VOLUMES (stage's crate): NONE IN 244,430 ENTRIES / 4,679 VOLUMES.** **NOTHING AGAINST M**: in no run did it lose or refuse anything that no guard would have kept, beyond its stated 70 bits. Two changes I would make: one clause (section 2, N) and the wording of the way out (section 5).

**CORRECTED with REPORT-11.** This page said that the stage's repair DELETES the person's own file, 546 of 546, and frees a file no folder names. That was wrong: I had measured that the file is under no name, not that it is gone. Asked of the inode, its contents are whole after the repair, 546 of 546. The four sentences are put right below; no count changed.

RUN on the crate at cad484287, M's `entry_own` and `entry_alone` cut out of the patch (c4ff0ef0f) unchanged; the road and `put_temp` are my host copies. Own cargo target folder `tgt10`. Counts: probe10-output.txt.
**What differs in the stage's crate and matters:** its check knows no damaged record and no inode without a name, so its repair always writes, and leaves a file that no folder names without a name. The rename writes parent and name in the entries' transaction there too, as section 1 shows.

**1. False refusals: none.** REPORT-9's 199,691 entries and 19,544 acts again, and 44,739 entries and 16,680 acts more with names that begin one another (`a`, `ab`, `abc`, `a.new`, `settings.new2`, `found-1` and `found-12`, 250 to 260 bytes). 26,560 cuts of ten acts, among them a first save, a save beside a sound `.new` and `.new2`, and a 253-byte name whose `.new` is too long to be stored. At no cut do two entries carry one number, and no inode says another name than its entry: nothing lags. No save stepped round a sound `.new`. `entry_alone` lists the folder on every act on versions 3 to 5: 3.4 ms a save against 3.0 with 4,000 names.

**2. The 838** (a save over the name). N is M with one clause more, see below.

| | another file lost, v6 and 7 | v3 to 5 | mounts no more | names of 302 bytes, of 168 |
|---|---|---|---|---|
| no guard | 795 | 795 | 4 (2 with long names) | 142 |
| C | 795 | 795 | 0 | 142 |
| B | 783 | 795 | 0 | 136 |
| my middle way | 443 | not run | 0 | not run |
| **M** | **265** | **277** | 0 | 48 |
| A | 0 | 795 | 0 | 136 |
| **N** | **0** | **12** | 0 | **0** |

M beats the middle way by the 178 flips where a NUMBER leads to a file whose name is one bit off: then two entries carry it, and `entry_alone` sees that. The 265 left are one bit in an entry's NAME that turns it into its neighbour's: the number stands once, but the name stands twice.
**N, one clause:** in `entry_alone`, count entries with this number OR this leaf: `e.inode_id == id || e.name == leaf`. The list is already in hand. RUN: 0 lost on versions 6 and 7; the same cost as M; 0 refused in 36,224 acts.

**3. The cost.** 70 bits of a settings file's inode block, version 7; the middle way costs 70 on this crate too (66 was the other crate). 0 bits on version 5. In all 70: copying out and saving under another name works; renaming the bad one away and saving anew under its own name works, and the bad one can then be deleted.
**When the LIST is damaged, "copy the file out first" does not save the file.** The name then reads another inode: 546 of 546 copies were not the person's own file (530 another file, 16 a folder). Their own is still whole but has no name, and the stage's repair leaves it so, 546 of 546, and calls the volume clean. Nothing on the system can reach it by a name.
**After a repair M does not refuse both names:** an inode that says exactly the name passes without `entry_alone`. Of 530 repaired lists called clean, 271 pass the wrong name and refuse the true one; a save there destroys the true file. With a copy, moving both names aside and saving both anew worked in 530 of 530.

**4. `.new2` to `.new9`.** A person's `.new2` is safe in every case. All eight taken: an error, 0 commits, `<path>` whole; deleting one frees the way. `.new` leading to `<path>` itself: refused; version 7 then saves by `.new2`; on version 5 every save of `<path>` fails, contents kept. `.new` leading to a folder: every save fails, as before.
1,684 cuts: `<path>` always the old file or the new, whole. **Leftovers pile up:** 980 cuts leave a `.newN`, and no later save removes it. While `.new` stays damaged, eight such cuts end every save of that file; a repair does not free the names. That is bounded and says an error, but nobody is told which files to delete. After a cut first save the only finished copy is `.newN`, which nothing in fs/ reads.

**5. The header** (opened after sections 1 to 4 were committed, at 7fbae7f34). Most of it agrees with my runs: versions 3 to 5, the save in place, the eight cuts, the unread `.newN`, `.new` leading to `<path>` on version 5. What it should not say, or should add:
- **"COPY THE FILE OUT FIRST", and the log line's "Copy the file out before any repair".** Right when the inode is damaged. When the list is, the copy is another file's, and after a repair the next save can destroy that other file. Say: "the name may show another file; look at the copy; do not repair this volume". The header does say no repair until the full cure; the log line, which is what a person sees, does not.
- **"a file of the same folder whose own entry is gone or damaged too".** "Too" reads as two faults. One flipped bit in one entry's name is enough: 265 of my 838. Its table flips numbers only, so its "0 lost" on versions 6 and 7 does not show this. N closes it.
- "the middle way 66": 66 on the crate at 2caf3833e, 70 on the stage's.

**6. Their probe and its figures** (first opened after commit 845f0f98e; READ, not run by me).
- **Can it fail? 11 of its 13 tests can:** they assert, and their own output shows 5 red without the guard, 3 with `entry_own` alone, 2 with version B's `.new2`. **The two that make the header's figures cannot:** `what_it_stops` and `what_it_costs` only print, and are "ok" with the guard off. An assert on "0 lost" (versions 6 and 7) and on 70 would hold them.
- **It flips numbers only,** so it cannot see the 265. Its cut keeps the first writes in order and treats a flush as nothing; mine also drops and tears writes between flushes.
- **The figures fit mine.** Cost 70 and 70. Number flips on versions 6 and 7 under M: 0 of their 582, 0 of my 573. `entry_own` alone: 96 lost of theirs, 178 of mine, both from names one bit apart; how many depends on the names. Versions 3 to 5: 74 of theirs, 12 of mine, all another folder's; theirs has 12 such files with numbers in among the folder's own, mine 3.

**Only a boot could show:** the guard and `put_temp` inside the kernel, the log line, the streamed save, the emptying of /var/orphans, and what prefs does with a leftover. Not run: a keyed volume; the image tool's own writer.
