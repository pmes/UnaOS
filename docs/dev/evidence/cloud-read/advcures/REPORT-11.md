# Eleventh read: the entry guard, version M2

**M2: FALSE REFUSALS NONE IN 244,430 ENTRIES** (4,679 volumes, 36,224 acts, 26,560 cuts); **ITS CLAUSE IS MINE; AGAINST M2: on versions 6 and 7 a save still takes a neighbour's file off its folder in 265 of 530 name flips, and deleting one condition in the patch stops it.** M2 is better than M and than no guard, and does nothing worse than either.

JUDGED: the patch at **e0af3a96d**. I ran the one at 95a32295e; in the code part the two differ only in the text of the log line, so the counts stand. RUN on the stage's crate (cad484287), M2's two functions cut out unchanged, the road a host copy. Own cargo target folder `tgt11`. Counts: probe11-output.txt.

**1. The clause is mine, character for character:** `e.inode_id == id || e.name == leaf`, and the same way past it when the inode says exactly the name. `entry_own` is M's, unchanged. So there is no entry that one passes and the other refuses.

**2. The 838 under M2 as written:** the same as my "M plus one clause", no row differs.

| another file destroyed, of 838 | versions 6 and 7 | versions 3 to 5 | names of 302 bytes, of 168 |
|---|---|---|---|
| no guard | 795, and 4 mount no more | the same | 142, and 2 |
| M | 265 | 277 | 48 |
| **M2** | **0** | **12** | **0** |

**3. The wrong entry found second: seen, and one line stops it.** My 838 did not hold these: I counted names that lead to another file, and here the name leads to the right one. Counted now, 92 names, every version, a save over the doubled name:

| neighbour's file | wrong entry first (265) | wrong entry second (265) |
|---|---|---|
| no guard; M | destroyed | its entry is dropped |
| A, M2, versions 6 and 7 | kept | **its entry is dropped, all 265** |
| M2, versions 3 to 5 | kept | kept |
| **M2 without the way past the list**, all versions | kept | **kept** |

The dropping is the crate's (`rename_once`, `retain`), as they say. "No guard here stops that" is not right: the guard is asked, and lets it by because the inode says exactly the name. **The cure is to delete** `(ino.parent != 0 && ino.name.as_deref() == Some(leaf)) ||` from `entry_alone`. RUN with it deleted:
- 0 refused in the same entries and 36,224 acts; the cost stays 70 bits.
- After a repair of my 838 M2 passes the wrong name in 536, and the next save destroys that file; without the condition in 12.
- The price: two listings a save on versions 6 and 7 too, 5.4 ms against 4.8 in a folder of 4,000 names. And a `.new` that leads to `<path>` itself then stops the saves of `<path>` there as it does on version 5; `<path>` stays whole.

A deletion under M2 does not have the fault: it takes one entry, 265 of 265 kept.

**"The file loses its name, not its contents; nothing frees it": yes.** 265 of 265 on version 7 under M2, and on version 5 under M: the contents are whole after the save, a new mount, 60 more acts and a repair. No name leads to it, the check says clean, and nothing gives the room back.

**The way out for a doubled name needs no repair:** move the name aside twice (each time the next file of that name shows), then give each file its own name back. Both files whole, saves go again, check clean: 2,650 of 2,650.

**4. My 12 on versions 3 to 5:** a flipped number that leads to a file of ANOTHER folder; those versions store no parent, so nothing says so.

**5. Their reviewer's third look beside my page.**
- It has, and I had not: the wrong entry found second; that a failed read of the list is reported as damage; that a file another task makes between `put_temp`'s two looks would be removed; the scan's cost in block reads; nine real images.
- I have, and it has not: **that a copy by the damaged name is another file's (546 of 546)**; that a repair makes M2 pass wrong names; that `.newN` leftovers are never removed. It calls eight cuts unlikely, and I agree.
- Its MEDIUM, "for good" (own folder number, 192 of 192): the refusal is right, "for good" is not. In my 70 bits, 64 of them that number, renaming the file away and back made it save again, 70 of 70. The header repeats "FOR GOOD".

**6. Can the probe fail? Yes, now.** I ran it from e0af3a96d on the stage's crate: 14 of 14 with the guard; with the guard off 8 red, among them `what_it_stops`, `what_it_costs` and the name-flip test. At 95a32295e the first two only printed. The 270 with the wrong entry second are still printed, not asserted.

**7. The words, read as the person would.**
- **"DELETES it (546 of 546)" is wrong, and the mistake is mine** (REPORT-10, now marked). The repair leaves the file whole and without a name. Put "leaves it without a name" there. "Do not repair this volume" stays right, for the 536 above.
- The log line, "The name can show another file: look at what is in it. Do not repair this volume", is clear and true. It names no way on. One can be added that I ran: "if it is your file, rename it away and back" (70 of 70 where the inode is damaged). Not if it shows another file: the renaming would then mark that file as this one.
- "FOR GOOD": see section 5. "No guard here stops that; it is the crate's": see section 3.

Only a boot could show the guard inside the kernel. Not run: a keyed volume; the image tool's own writer.
