BY THIS RULE THE ONE COMMAND CAN WRITE WHERE HE DID NOT MEAN: (1) a disk with data that still reads as EMPTY, which is overwritten whole and is taken first; (2) the wrong disk, if `install <number>` counts disks instead of naming a socket; (3) another system's start files kept inside our start partition; (4) the disk he started from, when the loader named none.

Judged: the rule with its changed lines, against cad484287, nothing run. My first reading, made before I saw the changes, is commit f71d5374ff. Paths are under `unaos/crates/kernel/src/`. On his own shape (one disk, macOS, a stick) none of the four arises, unless another system put its start files in our partition. The macOS remarks are my knowledge, not the tree's.

## The "(now)" claims

| Claim | Verdict | Ground |
|---|---|---|
| 1, the disk he started from | TRUE BUT NARROWER | The loader passes its start volume's FAT serial; it is looked for on the target itself, so a disk registered under another number is still caught, and an unreadable one is refused (`install/partition.rs:621-625`). No serial: the guard is off and every disk passes (`install/selfguard.rs:44-49, 254-256`). |
| 1, the live write grant | TRUE BUT NARROWER | One slot, SATA roots only. Today any live grant refuses every SATA disk (`install/selfinstall.rs:722-733, 2187-2192`). A grant can still be MADE on the root's disk; the slot and the serial stop it, not the grant. |
| 2, SATA only | TRUE for `install ssd`, NOT SO for the tree | The older partition installer also writes USB and the global disk (`partition.rs:442-444`). |
| 3, every write needs a grant | TRUE AS SAID | One function sends a write (`drivers/ahci.rs:1248`), it has one caller, and that checks the grant first (`drivers/block.rs:3249-3273`). After a reset the same command goes to the same address, and only if the same disk answers by serial and size (`ahci.rs:518-557, 675-678`). There is no TRIM. The read-back only reads. Putting a table back uses the table grants. |
| 3, cannot be changed or widened | TRUE | Fields private, no setter (`block.rs:3200-3231`). |
| 3, made only by the same functions | TRUE BY COUNT, NOT BY THE LANGUAGE | `WriteGrant::new` is `pub` (`block.rs:3214`): any kernel code could call it. Today one line does (`partition.rs:1527`). |
| 3, tested against that table again | TRUE FOR BESIDE ONLY | And against the copy in memory, not the disk (`partition.rs:1606-1646`). The whole-disk grant tests no table: only the verdict, the size and the start disk (`partition.rs:1553-1562`). |
| 3, sector 0 in none | TRUE for BESIDE | Grants begin at sector 1 (`partition.rs:1646`). EMPTY's grant includes it. |
| 4, a wiped head with a good backup is taken for blank today | CONFIRMED | `selfinstall.rs:114-122` says Blank when the first table fails and 64 sectors are zero; the backup is never asked. Blank gets the whole-disk grant, and `install ssd --write` writes it with no `--force` (769, 820, 879). |
| 10, first 4 KB | TRUE, and only on BESIDE | `selfinstall.rs:2138-2149, 2303`. |

## Findings, each with its line

**F1. EMPTY has no fence, so line 4 alone stands there. Two gaps are left.**
(a) The first MiB ends exactly where most tools put the FIRST partition: sector 2048. A disk whose head and tail were wiped keeps its first partition's opening sectors just outside the test. The 1,024 places, if evenly spread, stand about 490 MB apart on a 500 GB disk: a well-filled disk is always caught, a nearly new system with a few hundred MB can fall between them, and the same way every time. Volumes keep their maps at their beginnings, so look there.
> *4a. No table at all, AND the first 256 MiB and the last 256 MiB are all zero, AND the 1,024 places.* (About a second on an SSD, some fifteen on a turning disk. It covers the first partition, and on a Mac the start of macOS behind its 200 MB EFI partition.)

(b) "A sound table without a partition" does not look at sector 0. An old empty GPT can lie under a live old-style table; line 5 checks for that, line 4 does not. The plainest cure needs no whole-disk grant at all:
> *4b. A sound table without partitions is BESIDE with everything free: line 5's test of sector 0, its three grants, sector 0 never written. Only a disk with no table gets the whole-disk grant.*

**F2. `install <number>`.** The disk list is filled in socket order, but a disk that does not come up leaves no gap: the next takes its number (`ahci.rs:1179-1188`). So "2" can be another disk at the next start.
> *The number is the socket's, the same in every run, gaps and all. `install <number>` shows that disk's whole plan and asks; if that socket has no target it says so and stops, and never takes another. After `yes`, model, serial number and size must be those of the plan.*

**F3. "AGAIN (new): one grant, the pair's two extents".** A grant is ONE stretch (first, last). As one stretch it also covers whatever lies between the pair.
> *AGAIN: two grants, one for each partition, made from the reading the question showed. None is made after `yes`.*

The cut table of line 7 needs the two table grants as well. Today's reinstall over a whole-disk UnaOS writes a new table under a whole-disk grant (`selfinstall.rs:769, 879`): do not reuse it.

**F4. Somebody else's start files.** AGAIN formats the start partition. A system installed after UnaOS may have put its loader there; its partitions stay untouched and it no longer starts.
> *If the start partition's EFI folder holds any folder but BOOT, it stops: "Another system starts from the UnaOS start partition. Nothing was written."*

**F5. The loader named no disk.** Then the root may also be another disk's (`fs/bootdisk.rs:3562-3564`), and neither check holds the one he started from.
> *It stops: "It is not known which disk this computer was started from. Nothing was written."*

**F6. The second UnaOS, and the lock-out.** "A disk that holds a whole pair is AGAIN and nothing else" answers the one-disk case: sound. Left open: a UnaOS that FAILS line 6 (newer than the stick, or damaged) is "not ours", so BESIDE may put a second one next to it; when both read whole, line 8 stops every later install. Today's code refuses (`selfinstall.rs:2015, 2202`).
> *A partition with a UnaFS volume or our kernel in it, not AGAIN: not a target. "There is a UnaOS on this disk that cannot be replaced. It is left alone."*

**F7. Line 5b: true, and not enough.** On this Mac he would open Disk Utility, which fills the place it frees with a new partition; removing that gives the space back to macOS. He returns and reads the same sentence. No screen is needed, only the words; the kernel knows which line to print from the partition's type:
> *"\<model\>, \<size\>, has no room for UnaOS: it needs \<n\> GB in one piece that belong to no partition; the largest is \<m\> GB. Start macOS, open Terminal, and make macOS smaller: diskutil apfs resizeContainer \<its partition\> \<new size\>. (`diskutil list` shows the partition.) Do not make a new partition there. Then start from the stick and type install again. Nothing was written."* For an older Mac volume (HFS+): `diskutil resizeVolume`.

**F8. Line 9 may compare whole bytes:** without a live grant nothing else can write a SATA disk (`block.rs:3752-3773`). But every plan draws new random GUIDs (`selfinstall.rs:2004`): compare the disk, not the plan, or it always stops.

## The changed lines, one by one

- **2, order:** answered; sound, with "Another disk holds UnaOS" (add its model and size) and F2. A restored copy of a pair still passes as ours; the names are the only cure.
- **5 and 5a:** sound. His Mac's two copies agree and pass; so does Boot Camp, IF the protective entry itself (type EE) is excepted, since it matches no partition. Say so in line 5. Old Apple tables and extended partitions are refused today too (`selfinstall.rs:123-129`).
- **6b:** sound. The builder's question: line 6 needs NO key. Block 0 is plain on every volume (`unafs/src/fs.rs:1526-1545`), so a forgotten lock counts as ours. Say why no names appear: "It is locked: its accounts cannot be listed. All are deleted with their files." Open it with `mount_view`; `mount` may write (`fs.rs:1554-1574`). Name the accounts for an UNFINISHED install too: after an early cut they are still whole behind the mark.
- **The mark** holds the disk GUID, partition GUIDs and extents (`selfinstall.rs:1854-1867`): valid elsewhere only on a byte copy of the same unfinished install. Acceptable.
- **10, 64 places:** cheap (under a second on an SSD, seconds on a turning disk), and weak. In 500 GB they stand 8 GB apart: a stray 4 GB copy is seen about every second time, one sector never. The likely slip is at an edge: let some of the 64 be the last places before our stretch and the first after it. Never tell him "not touched" on this ground; the fence is the ground.
