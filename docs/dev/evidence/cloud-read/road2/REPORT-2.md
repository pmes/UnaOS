**By reading, his road now reaches the desktop from the internal disk: YES WITH NAMED RISKS.** The risks: whether the 2012 firmware lists the internal disk as `EFI Boot` (never measured, step 7), and findings 1 to 4.

# road2, second pass: f9cc07a0c, by reading only

Line numbers are f9cc07a0c, `unaos/crates/kernel/src/`; `SI` = install/selfinstall.rs. login.rs, lock.rs and power.rs are read at 505825219. Nothing was built or run.

## Findings

**HIGH 1. After a power cut, one natural command tells him the opposite of the truth. READ.** The plain write refuses on `unafs_present` alone (SI:742-746) and never asks whether the install finished. The half copy's first blocks already look like a system volume. SEES, typing `install ssd --write`: `install ssd: UnaOS is already installed on this disk. This version cannot install it a second time next to another system. Nothing was written.` DOES: shuts down, holds Option, finds no UnaOS there. The dry run and the beside command do ask (SI:2202) and work. No data lost. CURE: ask `unfinished_on` there and print the beside command.

**MED 2. "Start from the stick" sends him in a circle. READ.** Running from the internal disk, `install ssd --write` answers `UnaOS is already installed on this disk. This computer is running from it. To install again, start from the stick.` (SI:726). From the stick he is told this version cannot install it a second time (SI:744). CURE: drop the last sentence when another system is on the disk.

**MED 3. The one sentence is not there on the road he is most likely to repeat. READ.** From the internal disk's session, the same beside command (and the dry run) meets the boot-disk check first (SI:2184): `install ssd --write --beside: REFUSED — boot-device (this disk is the one the system booted from). Nothing was written.` CURE: test for the finished install first.

**MED 4. He is told which disk he is on in one direction only, and late. READ.** Started from the stick with an installed disk present, after sign-in a dialog says `Two disks with UnaOS` / `Only the disk this computer was started from is in use. The other is left as it is. To use the other, start the computer from it.` (fs/bootdisk.rs:3608). It does not name the disk. Started from the internal disk with the stick in: nothing, since only SATA and NVMe candidates set the mark (install/ahciroot.rs:109). The unlock form is the same in both cases. CURE: name the disk on the unlock form.

**MED 5. The ending can be lost. READ.** `ending` posts once; if a dialog already waits, or the lock is busy, the post is dropped (video/dialog.rs:195-206) and only the serial log says `shown=0` (SI:587). The twin notice puts itself back; this does not. The terminal's last line still carries the Option advice. CURE: retry.

**MED 6. Shut Down and Restart do not know an install is running. PARTLY READ** (the `prelude` in power.rs and its confirm dialog, not every caller). Ctrl-C answers `The install cannot be stopped halfway. It goes on.` (shelltask.rs:495); the menu gives only its usual question. COST: a half copy, then finding 1.

**LOW 7. Places that stand still with the copy healthy. READ.** `Reading the boot files.` (dry run and write: over 84 MB from the stick, no count); `Copying the boot files.`; after `4,096 of 4,096 MB`, blocks the system changed meanwhile are copied again without a word; the disk's save before the read-back; the writing half of the grow. Durations not known by reading. After 10 minutes without a key the screen goes dark and locks (video/lock.rs:52): he may think it died.

**LOW 8. Words he cannot know, or that say too much. READ.** `UNAOS_AHCIROOT build`, `sectors=`, `verdict=stranger`, `slots`, `lba`, `UnaFS fsck=ok`, `token-mismatch`, `foreign=`. The dry run's `plan:` line prints the token followed by `;` (SI:2029): copied from there, it is refused. `The copy was read back and is the same`: true of every block sent, but a disk may answer from its own memory (fs/readback.rs says so). `Checking the copy: N MB read` has no total. `pick EFI Boot` promises a name the firmware gives, not UnaOS.

## The first report's findings

| | now |
|---|---|
| H1 keyed stick refused | CLOSED. The running system's key opens the copy (SI:291-295, unafsmirror.rs `open`); the dry run makes the write's own checks (SI:363, 2178) |
| H2 dead screen | CLOSED. Shell task; MB count at most once a second (SI:244); see 7 |
| M3 erase command on his screen | CLOSED. `Erasing the whole disk is a separate command with its own dry run: install ssd --erase-stranger` (SI:750) |
| M4 how to start it | CHANGED: a dialog, not focused, that stays until OK; see 5 and step 7 |
| M5 24 words do not sign him in | OPEN |
| M6 three refusals | CHANGED: one sentence from the stick; two others from the internal disk (2, 3) |
| M7 which disk | CHANGED: the root follows the start disk; the telling is half done (4) |
| M8 "verified", "byte-identical" | CLOSED: `read back and the same: …`, `the first 4 KB of the N existing partitions as before` |
| L9 2015 laptop | WITHDRAWN (he has the 2012 model) |
| L10 `--fixture` on his line | OPEN (SI:966) |
| L11 jargon | OPEN (8) |
| L12 stale FLIGHT35 §5, §8 | OPEN: it still says "Leave the card in"; the screen says remove it |

## The road

| step | he types; what he sees | on which disk |
|---|---|---|
| 5a dry run | `install ssd --dry-run`: `install ssd: UnaOS will be copied from …`; `Reading the boot files.`; `install ssd (dry run, nothing written): ahci:0 <model> sectors=… verdict=stranger`; `plan: beside(…)`; `beside: the N existing partitions stay as they are; UnaOS goes in the free space`; `to install it (administrator; UNAOS_AHCIROOT build): install ssd --write --beside BESIDE-0-<sectors>` (SI:2046-2055). From `install` on, that text is the working command, character for character; capitals do not matter | internal: nothing |
| 5b write | the same first two lines, then `Writing the partition table.` | internal: unfinished-mark, then the tables |
| 6 copy | `Copying the boot files.`; `Copying the system: 1,234 of 4,096 MB` (:1557); `Reading the copy back: … of 4,096 MB` (:254); `Checking the copy: N MB read` (:258); `Giving the system the whole partition, and checking it again.` (:1790) | internal: start files, volume with the same password and 24 words |
| 6 end | `install ssd --write --beside: read back and the same: n of n start files, 4,096 of 4,096 MB of the system; UnaFS fsck=ok, the first 4 KB of the N existing partitions as before — reboot holding Option and pick EFI Boot` (:2326) | internal: start sector, written last |
| ending | `UnaOS is installed` / `The copy was read back and is the same.` / `Shut down and remove the stick. To start UnaOS,` / `hold Option at the start and pick EFI Boot.` [OK] (:583). In the SD slot it says `remove the card` | complete |
| 7 restart | the firmware's picker. Without Option: probably the other OS, nothing said. PARTLY READ: the name and whether it is listed are the firmware's (FLIGHT35 A7) | no change |
| 8, 9 | `This disk is locked`, `Type your password to start UnaOS`, `Unlocking the disk... s.d s` | internal |
| 10, 11 | `Log in to UnaOS`, the same password again; then the desktop, which does not say which disk | internal |

## The slips

- **(a) Stick left in:** finding 4. Install typed from the internal session: findings 2 and 3; nothing written.
- **(b) Typed twice:** same session or from the stick, both forms: the one sentence `UnaOS is already installed on this disk. …` (SI:744, 2157). During the copy the second line waits its turn, then gets it.
- **(c) Power lost** in the copy, the read-back, the check or the grow: the mark still stands, the disk does not start, it is no root. The stick's next session says nothing by itself. The dry run says `UnaOS goes in the two partitions of the install that did not finish`; the same command works, **from the beginning, not from where it stopped.** In the last write: one sector, old or new; if new, the install is complete though he never saw the ending, and the stick then says so. If the grow is refused, the volume keeps its size and the end says nothing of it (SI:1808).
- **(d) Wrong password, then words:** unchanged: `Wrong password or recovery key`, no limit, typed words stay to be mended. Then `Log in to UnaOS` wants the password all the same.
- **(f) Dry run skipped:** `install ssd --write: REFUSED — this disk is not ours (foreign=… …). Nothing was written.`, the beside command with its token, and the M3 line above.
- **Erase dry run:** `install ssd --erase-stranger` writes nothing: `Erasing the whole disk (dry run, nothing written): <model>, N MB. This would be lost:`, then `1: <partition name>, N MB` or `no name` (SI:1638-1646); no system or file is named. Then `to erase all of it and install UnaOS alone: install ssd --write --erase-stranger ERASE-0-<sectors>`. That differs from the beside command by its option and token word; the number is the same. No single-character slip turns one into the other, and there is no further question after it.

**Not covered by a lane as far as I read:** `test_install_ssd` at f9cc07a0c is still built without LOGIN, so its volume has no key; `test-road` exists on the stage only and must be run on the merge. **Not followed:** NVMe, a stick that appears after 20 s, how the ending behaves under the lock screen, `wm` drawing.

## What the guide must say, in the order he meets it

1. Write the 24 words on paper before pressing Enter. They are shown once, and one Enter removes them.
2. The words open the disk; they do not sign you in. Choose a password you will not lose: nobody can reset it for you.
3. If the power goes before the words appear, the disk may have no lock. Say so; do not go on.
4. In the terminal type `install ssd --dry-run`, then the command on its last line, from the word `install` on.
5. Plug in the charger, leave the lid open, do not choose Shut Down or Restart. A line may stand still, and the screen may go dark and lock: press a key and sign in.
6. If it stopped or the power went: start the stick, type `install ssd --dry-run` again, then its command. It begins again. Do not use plain `install ssd --write`.
7. Never type a command with the word `erase`.
8. At the end: shut down, take the stick out, press power and hold Option at once until the disks appear. Pick `EFI Boot`. Every start of UnaOS needs Option; without it the other system starts.
9. If no `EFI Boot` appears, stop and tell us. Nothing is lost.
10. If the other system offers to initialise or repair a disk, say no.
