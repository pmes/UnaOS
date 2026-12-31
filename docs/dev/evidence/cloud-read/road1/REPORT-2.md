**By reading, does his road now reach the desktop from the internal disk: YES WITH NAMED RISKS. The first one is at step 7 (the firmware).**

C = f9cc07a0c, read as the tree on the card; A = 505825219. Nothing built or run. Paths are under `unaos/crates/kernel/src/`; SI = `install/selfinstall.rs`, BD = `fs/bootdisk.rs`.

## My first findings at C
| | was | now |
|---|---|---|
| 1 HIGH | keyed root, install refused | **CLOSED.** READ. SI:293, :1576, :1792; `install/unafsmirror.rs:224-237` |
| 2 HIGH | words open the disk, sign-in still wants the password | **OPEN**, `login.rs` and `users.rs` are the same files as in A |
| 3 HIGH | no firmware boot entry | **OPEN; the words CHANGED.** Still no SetVariable. A dialog now says "Shut down and remove the stick", then Option + EFI Boot on a Mac, the start menu elsewhere (SI:572-588) |
| 4 MED | words shown once; lost, or never made, on a cut | **OPEN**, same files as in A |
| 5 MED | frozen screen | **CLOSED** (`shelltask.rs:47`; progress SI:1557, :1570) |
| 6 MED | erase command printed on a refusal | **CLOSED** (SI:749-750) |
| 7 LOW | internal volume always root | **CLOSED but for finding B below** (BD:3562) |
| 8 LOW | half copy's accounts | **CLOSED** (`fs/unafs.rs:8687`; blank installs too, SI:872) |
| 9 LOW | mistyped word, same message | **OPEN**, same file as in A |

**The key, in every state you named: held. READ.** First session: parked at keying (`users.rs:4090`). After a restart, by password or by words: parked at the unlock
(`unafs.rs:4078`). A second administrator: the key belongs to the open root, not to the person. Nothing clears it while the root is open. If it is missing, the install refuses before
the first write (SI:293). A wrong key would not be noticed (the copy's open checks only that a key is present, `unafsmirror.rs:233`), but I found no way to one: the copy has the source's own slot, and the data is not enciphered.

## Findings
**A. HIGH, step 7: the firmware is still the unproved step. Our side READ, the firmware PARTLY.** The dialog is right for a Mac if the product name was read (`hw.rs:781`); if not, he is told F12.
The terminal's last line says "reboot holding Option" with no word about the stick (SI:2330). If he does not hold Option, the other OS most likely starts and he may think the install failed. No lane shows the Mac words.

**B. MEDIUM, slips a and later stick sessions: the start-disk rule gives up by the clock, not after a wait. READ; whether his machine gets there, PARTLY.**
The 20 s count from boot, not from the first ask (BD:3554, :3570). After that, ONE failed or busy read of the stick is enough (:3573, :3586), and the internal disk is then root for the whole session. A slow boot or
a slow stick gets there. The same password opens it, no screen names the disk, and "Two disks with UnaOS" is NOT shown (it needs the other branch, :3580). He believes he is on the stick; his files go to the internal disk.
An install typed then is refused and writes nothing (SI:722-733, :2186-2190); it cannot copy the disk onto itself (:2200). Cure: count from the first ask, retry a busy read, and show the dialog here too.

**C. MEDIUM: an installed disk cannot be installed again from UnaOS. READ.** Beside: refused (SI:2202). Erase: refused when UnaOS stands next to another system (:763). `--force`: refused, his disk is "not ours" (:739). `--force` with the erase token: not a
command (:996). With finding 2, a forgotten password on the internal disk leaves only deleting our two partitions from the other OS; no message says so.

**D. LOW: what the read-back cannot see. READ.** The digest is of the bytes handed to the driver (`fs/readback.rs`), not of a second read of the stick. If the stick misreads without an error, the wrong bytes are written and "the same". The volume check then sees
damage in the structures, never inside a file. "The copy was read back and is the same" means the same as what was read.

**E. LOW: a grow that fails half-way still passes. READ.** Any grow error counts as good (SI:1805-1807). The crate says one can come after its first commit landed (`unafs/src/fs.rs:7163`). The volume opens at its old size, unchecked since; he is told only success.

## Your questions
**(2) Start disk. READ.** The loader passes the FAT serial of the partition it was loaded from (`crates/bootloader/src/main.rs:193-250`), also when the firmware took the fallback file. Both stick makers and the installer draw a random serial, so it counts.
*Nothing passed (0):* as before, the internal volume is root (BD:3564). *From the internal disk, stick left in:* internal, at once. *From the stick, internal disk half-copied:* stick; the half copy is never asked (`ahciroot.rs:71`). *Both open with one password:* the rule runs before the unlock form, so the password decides nothing.
*Writes to the twin:* on the stick's session no SATA write grant exists, so nothing can reach the internal disk. The other way round the stick is an ordinary USB disk: its accounts and journal are not opened, but its FAT side can get a dirty mark or his own files (PARTLY READ). "Unchanged in every byte" is guaranteed only for the internal disk.

**(3) Read-back. READ.** Covered: the copied span with the key slot, and every sector the grow wrote. The start files, the table and the start sectors have checks of their own. Not covered: writes the check's own mount may make (it can finish an old deletion, SI:1576, not noted).
On a mismatch: stop, start sector never written, the "unfinished" mark stays, the disk does not start, the same command runs again (SI:2306-2308). The place is named on the serial line only (:450). The glass shows MB copied, then MB read back, then the check. Time: at least 4096 MiB written and read back once, and the structures checked twice; the stick likely sets the pace.

**(4) Erase. READ.** `install ssd --erase-stranger` lists each partition's name and size (not files), runs the write's own checks, then prints the token (SI:1631-1652). The token is only port and sector count (:1625): it never expires, holds after the contents change, needs no dry run, and
carries the same numbers as the BESIDE token. It fails on another port or another size; a twin model in the same port matches. No one-letter slip leads there: another option AND another word are needed. `--force` skips only "UnaOS is already here" (:763, :769), never the
stranger, start-disk, running-root, source, key or plan checks. On our own whole-disk install it replaces everything with no token. The erase body to its end is the plain write's; I found no step peculiar to it that fails.

**(5) On his road, in no lane. READ.** The Mac ending; the 20 s branch and its busy read; a mismatch on the real copy. `test-road later stick|disk` passes on ANY UnaFS root (`roadboot.sh`, A), so it would not notice the wrong twin: make it require `src=`. No lane types the erase. `test-road beside`, after the merge, does run the keyed copy.
