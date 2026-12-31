**BY THIS RULE HE CAN LOSE WHAT HE DID NOT MEAN TO (only his own old UnaOS files, never macOS), AND CAN BE LEFT STUCK:** (A) the plan with names leaves out the word "files"; (B) a damaged UnaOS is "not ours", and he is told to shrink macOS; (C) he made room, but Disk Utility filled it with a partition; (D) he types `install` in the installed UnaOS, and the rule has no sentence; (E) an install that stops after its first write has no sentence.

Read cold, from his side; nothing run. Tree = cad484287 (`SI` = install/selfinstall.rs). No new screen, option or question is needed. **OWN** = my own knowledge of Macs, not from the tree, not checked.

## The walk

**1. First install, macOS fills the disk.** 5b is true, but "there" points at nothing and it does not say how (today's text names the command, SI:1993).
- OWN: this Mac runs at most Catalina, normally on APFS. `diskutil apfs resizeContainer disk0s2 <size>g` in macOS's Terminal shrinks macOS, keeps its files and leaves free space. It differs for an older macOS (HFS+, Core Storage) or another number than `disk0s2`; local snapshots can make it refuse.
- **(C)** OWN: Disk Utility instead puts a new partition in the space. He "made room", comes back, and reads the same sentence.
- Rounding can send him round twice: macOS counts GB by thousands, the tree by MiB.
- Room made: "It goes into the free space, 100 GB. The other partitions are not touched." Clear and true. Yes costs him nothing.

**2. The AGAIN plan.** The long form is honest. What misleads:
- **(A)** "Its accounts are deleted: peter." says nothing of files. The stick has a `peter` too, so he thinks "same account, fine", and a year of files is gone.
- "Replaced": OWN: reinstalling macOS keeps files, so he expects that. Nothing says what comes instead. With both said, one yes is enough.

**3. After a half-way stop.** The same command takes it up. But it calls a half copy "already on this disk", with files to delete.
- By 5a a table cut in mid-write is "left alone": stuck, unless the mark is asked first.
- **Can macOS be left unable to start?** Its partition and sector 0 are outside every grant, AGAIN never writes the table, and no firmware start entry is set. One narrow state in BESIDE: power lost while the first table is written. The backup is whole by then (install/gpt.rs `add_entries`). OWN: firmware should use it; not checked. If not, no screen says why; the stick still starts and `install` mends the table. That goes in the guide.

**(B) The UnaOS he wants to repair.** A bad kernel file or first block is a likely reason to reinstall, and exactly that fails line 6. He reads "named like UnaOS but is not", then "no room, make the other system's partition smaller": the wrong cure. "Two whole pairs: it stops" has no sentence.

**4. The lock lines.** From the stick there is normally a lock: the first-user form made it (fs/users.rs:4062) and the copy carries it.
- "No lock yet": which disk? "Yet" promises one; I found no command that adds it later (users.rs:4066 calls it owed).
- "Same lock and password as this system": he may think of macOS, and does not learn that the 24 words open it too.
- "Could not be read": whose, and does it go on? For the stick's it must stop; for the old volume's it does not matter and is not said.
- Forgotten password: replaceable. Line 6's block is read before any key is asked for (fs/unafs.rs:478). He must read "for good", or he may hope the new password opens the old files.

**5. Two targets.** From this plan he would not know that a number exists. With one disk he never meets it.

**6. After yes.** The rule is silent. The tree shows MB counts and a dialog with how to start (SI:583): keep them.
- **(E)** "Nothing was written." is false after the first write. Some stops today say "run the install again" (SI:556-561); others end in "not trustworthy" or "FAILED" with no next step (SI:1563, 1676, 2290).
- Line 10's comparison, line 9's stop and an answer other than `yes` have no words.

**(D) `install` typed in the installed UnaOS**, the natural way to "update". Line 1 rightly refuses, without a sentence.

## Changed sentences

| old | new |
|---|---|
| Install UnaOS on \<model>, \<size>. | Install UnaOS on the disk inside this computer: \<model>, \<size>. |
| 5b … Make the other system's partition smaller there first. | \<model>, \<size>, has no room for UnaOS. It needs at least \<n> GB of free space outside every partition; the largest free piece is \<m> GB. Start macOS and make macOS's partition smaller. Make no new partition in the space. Then start from this stick and type install. Nothing was written. *(The exact command goes in the guide once tried on this Mac.)* |
| UnaOS is already on this disk. It is replaced: … / Its accounts are deleted: \<names>. | UnaOS is already on this disk. Everything saved in it is deleted for good, all accounts and all files, even if the install is stopped. This stick's UnaOS takes its place. To keep those files, answer no and copy them out first. The other partitions are not touched. |
| (unfinished: the same words) | An install of UnaOS on this disk did not finish. It is done again from the beginning. The other partitions are not touched. |
| Another partition is named like UnaOS but is not. It is left alone. | This disk has UnaOS partitions that are damaged or not complete. They are left alone. To install there, delete UNAOS-ESP and UNAOS-UNAFS in macOS, then type install again. *(Also for two pairs.)* |
| 5a … It is left alone. | … It is left alone. Start macOS, run First Aid on this disk in Disk Utility, then try again. *(OWN. For a failed read: "\<model> could not be read. Nothing was written. Type install to try again.")* |
| The disk is empty. UnaOS takes all of it. | This disk has no partitions. UnaOS takes all of it; anything still on it is lost. |
| It gets the same lock and password as this system. | It is a copy of this stick, with your account and files. The stick's password and its 24 words open it. |
| This disk has no lock yet. | It will not be locked: anyone with this computer can read its files. |
| The lock could not be read. | This stick's lock could not be read. Nothing was written. Start from the stick again and type install. |
| Another disk holds UnaOS. It is left as it is. | Disk 2, \<model>, holds UnaOS and is left as it is. To install there instead, answer no and type: install 2 |

## Missing lines, one each

1. *Line 1:* "UnaOS is running from this disk and cannot replace itself. Start from the UnaOS stick and type install. That deletes everything saved here."
2. *No target:* "No disk inside this computer can take UnaOS. Nothing was written."
3. *Answer not yes:* "Nothing was written. Type install to see the plan again." *Line 9 the same, after* "The disk changed since the plan."
4. *After yes:* "This takes several minutes. Keep the charger in, the lid open and the stick in."
5. *Every stop after the first write:* "The install stopped. UnaOS on this disk does not start. The other partitions were not written. Type install to do it again."
6. *Comparison differs:* "Another partition on this disk changed during the install. That must not happen. Start macOS and copy your files to another disk before anything else."
7. *End, as the last line in the terminal, since the dialog can be missed:* "UnaOS is installed. Shut down, take out the stick, hold Option while the computer starts, and pick EFI Boot. Without Option, macOS starts."
8. *Rule:* the unfinished mark is asked before 5a.
9. *Rule:* GB as macOS counts them, need up, free down.
