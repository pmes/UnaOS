BY THIS RULE THE ONE COMMAND CAN WRITE WHERE HE DID NOT MEAN: (1) a disk with data on it that reads as EMPTY, which the new line 2 now takes FIRST; (2) a partition only the old-style table in sector 0 knows, taken as free space; (3) a UnaOS he meant to keep: two disks with UnaOS, or a restored copy; (4) another system's start files kept inside our start partition; (5) the disk he started from, when the loader named none.

FIRST READING, committed before the changed lines were opened. Judged: the 71-line rule plus the changed line 2 and the account names, against cad484287. Nothing run. Paths are under `unaos/crates/kernel/src/`.

On his own shape (one disk, macOS, stick) none of the five arises unless another system put its start files in our partition.

## The "(now)" claims

| Line | Verdict | Ground |
|---|---|---|
| 1, the disk he started from | TRUE BUT NARROWER | Known by the start volume's FAT serial, from the loader. It is looked for on the target itself, so a disk registered under another number is still caught; an unreadable disk is refused (`install/partition.rs:621-625`, `install/selfguard.rs:360-375`). NOT SO for "never not known": with no serial the guard is `Disarmed` and every disk passes (`selfguard.rs:44-49, 254-256`). |
| 1, the live write grant | TRUE BUT NARROWER | One slot for the machine. It names a SATA root only (a stick's root never has one). Today ANY live grant refuses EVERY SATA disk (`install/selfinstall.rs:722-733, 2187-2192`): stricter than the rule. The installer cannot take the slot while the root holds it (`drivers/block.rs:3704-3720`), but it can MAKE a grant on that disk: only the slot and the serial stop it. |
| 2, SATA only | NOT SO for the tree, TRUE for `install ssd` | The older partition installer also writes the global disk and USB (`partition.rs:442-444`). "First by port" is today "first that is not the start disk", with no word about the others (`selfinstall.rs:79-91`). |
| 3, the fence | TRUE BUT NARROWER | Real, and judged before any sector moves (`block.rs:3249-3268`). BESIDE: free space, plus sectors 1 to the end of the first table, plus the BACKUP table at the disk's end; sector 0 is outside (`partition.rs:1606-1646`). But the installer makes its own grants, at any time; nothing fixes them at the question. And EMPTY, and today's reinstall over a whole-disk UnaOS, get the WHOLE disk (`partition.rs:1553-1562`): no fence there. |
| 10, first 4 KB | TRUE BUT NARROWER | Only on the BESIDE road (`selfinstall.rs:2138-2149, 2303`). A write into the middle of macOS reads "as before". It proves the starts of the partitions, no more; the fence is the protection. |

## Findings, each with one line for the rule

**F1. EMPTY is too easily true (lines 4 and 2).** Today `probe` calls a disk blank in two ways (`selfinstall.rs:113-122, 144-145`), and both can be wrong. No table and 64 zero sectors: true of a disk whose start was wiped but whose BACKUP table and partitions are whole; true of a table-less volume that begins later (btrfs keeps its first block at sector 128, ISO 9660 at 64). "A table without entries": only the FIRST copy is read, and sector 0 is not looked at (`amber_core/src/gpt.rs:577-596`), so an old empty GPT under a live old-style table, or beside a full backup copy, reads as empty.
Safe today, refused and not empty: an old Apple table, an old-style table with extended partitions, and a bad first table with a good backup, as long as sector 0 is not zero (`selfinstall.rs:123-129`, then `install/gpt.rs:343-399`).
> *4. EMPTY: the first 2 MiB and the last 2 MiB of the disk are all zero; or both copies of the table are whole, the same and without entries, and sector 0 names no partition but the protective one. Anything else is not empty and is not written.*

**F2. Free space that is not free (line 5).** Free space comes from the GPT alone (`install/gpt.rs:305-320`). A partition made later by an old-style tool is in sector 0 only.
> *A stretch that any partition named in sector 0 touches is not free.*

**F3. One disk, UnaOS beside macOS, free space left.** By the text it is AGAIN: "none of ours" fails. No reading gives a second UnaOS while the first passes line 6. But when it FAILS line 6 (a newer volume than this stick reads, a damaged one, a changed name), line 8 leaves it alone, so line 5 is met: a second UnaOS goes beside it; once both read whole, line 8 stops every install from then on. Today's code refuses here (`selfinstall.rs:2015, 2202`).
> *"None of ours" means: no partition holds a UnaFS volume or our kernel. If one does and it is not AGAIN, this disk is not a target: "There is a UnaOS on this disk that cannot be replaced. Nothing was written."*

**F4. Two disks, the blank one taken.** Model and size are not enough. No order is right both ways; the new one errs on the side that deletes nothing, so keep it and say it.
> *If a disk with UnaOS was passed over, the plan says: "The UnaOS on \<model\>, \<size\> is not replaced and stays as it is."*

**F5. Two disks that both hold UnaOS, started from the stick.** Both are AGAIN and the first by port loses its accounts. The names are a real stop; they need the other disk named beside them. He can steer by starting from the UnaOS he wants to keep, but only if the grant check becomes "this disk"; today it refuses all (`selfinstall.rs:727`).
> *A root on one SATA disk excludes that disk only.*

**F6. The old volume does not open.** Line 6 needs no key: block 0 is plain on every volume (`unafs/src/fs.rs:1526-1545`). So a volume with a forgotten lock passes and AGAIN goes ahead, which is right: it is his only way back in. The accounts do need the key: the view that writes nothing refuses a locked volume (`fs.rs:1561-1574`). `mount` may write (`fs.rs:1554-1555`): use `mount_view`. An unfinished install needs the names too: after an early cut the old accounts are still whole behind the mark.
> *"Its accounts are deleted with all their files: anna, ben." or "It is locked or damaged: its accounts cannot be listed. All of them and their files are deleted."*

**F7. Somebody else's start files (line 7).** AGAIN formats the start partition; another system installed after UnaOS may have put its loader there.
> *If the start partition's EFI folder holds any folder but BOOT, it stops.*

**F8. The loader named no disk (line 1).** The code passes every disk, and the root may be taken from another disk (`fs/bootdisk.rs:3564`).
> *If the loader did not say which disk it came from, it stops: "It is not known which disk this computer was started from. Nothing was written."*

**F9. The fence must be fixed.** Today's reinstall over a whole-disk UnaOS writes a new table under a whole-disk grant (`selfinstall.rs:769, 879`): the opposite of line 7.
> *All grants are made once, from the reading the question showed; none after `yes`. AGAIN gets the two partitions as two ranges and no table.*

**F10. Line 9 can stop wrongly in one way only.** Nothing else can write a SATA disk without a live grant (`block.rs:3752-3773`), so whole bytes may be compared. But each plan draws new random GUIDs (`selfinstall.rs:2004`).
> *The disk is compared, not the plan; the drawn GUIDs are kept from the first reading.*

**The mark on another disk** holds the disk GUID, partition GUIDs and extents (`selfinstall.rs:1854-1867`), nothing of the physical disk: valid only on a byte copy of the same unfinished install. Acceptable with the names.
