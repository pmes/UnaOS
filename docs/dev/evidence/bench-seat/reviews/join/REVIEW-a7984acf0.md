# Review: exec-join, a967fedaa..a7984acf0 (code ends at ca555b921)

Read by sha only. Nothing was built, booted or run. Line numbers are at a7984acf0, paths under `unaos/crates/kernel/src`.

## Verdict

Nothing here blocks the join. F41, F43 and F45 are closed, F40 and F42 partly, F44 is open and queued.
Two new findings, F46 and F47, should be fixed before anyone installs from nobody's desktop on a real machine. F48 and F49 are low.

## F40-F45

| Finding | State | Why |
|---|---|---|
| F40 plugged UnaFS stick opened at nobody's desktop | partly | Global and USB handles are held in `bind_mount` (`fs/unafs.rs:686`, `:715`, `:7673`), and the verdict ends when a disk is chosen (`:767`). A card in the internal SD reader is still opened: F46. |
| F41 Orin login image refuses its own update | closed by reading | `selfup_tegra.rs:123` surveys before the veto at `:126`. Never run on the board; owed in `orin-queue.md`. See F48. |
| F42 SSD install has no source at nobody's desktop | partly | There is a source now (`install/selfinstall.rs:216`, `:228`). The rule that picks it, and what the person is told, have gaps: F47. Type-checked only, by the ledger. |
| F43 witness could not pass on a `unafs` build | closed | The ledger gives a QEMU run at ca555b921: `holes=0 refused=31 served=12 skipped=0 -> PASS`. I did not see the log. The new leg has no red run, which SR10485 says itself. |
| F44 "chosen" is one bit for all disks | open | Queued as CHOSENONEBIT, and the limit is stated in SR10482. |
| F45 late load drops pairings made in memory | closed | `fs/holocron.rs:993-1001` and `:1045`. See F49 for what the merge leaves. |

## The areas asked about

### F41: can nobody, or a planted disk, get an update applied?

- **By nobody:** no administrator is asked, now or before this delta. The payload is checked only against `UPDATE.SHA` on the same volume (`selfup_tegra.rs:171`). Whoever can write the boot stick can already replace its kernel. The delta gives back what a login image had lost.
- **No root found:** a disk that can be pulled is still refused by the veto.
- **From a planted disk:** possible in one narrow case, F48. The writes go to the planted disk's own files, not to the machine's disk.
- **A busy or unread disk at the survey:** no root, so the update is refused on that boot. That is the safe side.

### F42: can a planted stick be installed over the machine's disk without an administrator?

- **At nobody's desktop: yes.** The install is allowed there by design (`fs/users.rs:5963`), and one planted stick with the two file names is a valid source. The person at the glass must still press or type the confirm. They could also boot that stick, so the gate is not weaker. The problem is that they are not told whose UnaOS they are installing: F47.
- **With accounts read: no.** `admin_authority` answers `no-admin-session` (`fs/users.rs:3599`), and `none_chosen()` is false, so the new source rule is not reached.
- **Accounts store unreadable and no root found:** the table is not loaded, so the gate lets `install*` pass, and `none_chosen()` can be true. The seat stays in doubt and does not open the desktop (`seat.rs:1042`). I did not trace whether the installer or a shell can be reached from that screen. If it can, the answer there is yes.
- **None found:** refused, "no attached disk carries UnaOS; plug in the UnaOS stick".
- **Two or more found:** refused, with their names. Both refusals come before the write grant (`selfinstall.rs:494` against `:530`).
- **Target guards are unchanged:** a stranger's disk needs the typed token, the boot disk is refused, and the shell needs `--force` over a UnaFS volume.

### F40: other bind roads for a removable UnaFS handle

- `bind_root_try` and the `ahciroot` line take SATA or NVMe only.
- `main.rs:2604` mounts the Orin's microSD directly, past the guard, as before. The block layer refuses writes through that handle.
- `keyboot_bind` mounts with a key a person typed. I did not follow it further.
- The open road is `BlockHandle::Sdhc`: F46.

### F45: the merge

Held records win per class and key, new ones take free places, and the rest are counted on the wire. A refused file no longer empties memory. The held copy is wiped. F49 has the leftovers.

## New findings

### F46, medium: a card in the internal SD reader still counts as the machine's own disk
`fs/unafs.rs:7674-7678`, `fs/unafs.rs:618`, `fs/fat.rs:2017`

- `bind_unheld` answers `pulled = false` for every handle but USB and Global, and the probe walk admits `Sdhc`.
- On an x86 build with `sdhcblk`, at nobody's desktop, a stranger's card with a UnaFS volume and a queued reclaim is bound by `snap list` or the install plan. The bind can write it. This is F40 again on another slot.
- The FAT side holds fixed disks as well once nobody's desktop is decided (`fs/bootfat.rs:389`). The UnaFS side has no such step.
- **Fix:** count `Sdhc` as pulled here, or hold every handle once `nobodys()` is set. Add a card leg to the witness.

### F47, medium: the install source can be the wrong disk, and the person is told too late
`install/selfinstall.rs:228-258`, `:294`, `video/install3.rs:661-684`

1. **Not named before the confirm.** The window's confirm screen shows the target only. The source first appears in the `snapshot` stage, after the press. The shell's dry run prints only `src.name()`, for example `usb`, without the product name (`:294`). A stranger's disk (`beside_text`, `:1051`) gets no source in its plan. SR10486 says the plan names the disk; that is true only of the slot name.
2. **A USB stick beats the UnaOS card.** "Can be pulled goes before fixed" uses `fat::removable`, which is false for the SD reader. With the person's UnaOS card in the reader and a planted stick in a port, the stick is taken silently. It should be "more than one".
3. **A disk that cannot be read counts as not carrying UnaOS.** `carries_unaos` returns false on any mount or read error (`:113-121`). With two UnaOS sticks and one busy, the other becomes "the one".

- **Scenario:** nobody's desktop, a forgotten or planted stick in a port, one press on Install. The machine then boots that stick's kernel from its own disk.
- **Fix:** pick the source before the confirm and show it there with its product name. Pass that choice to the write and refuse if it changed. Refuse on an unreadable disk. Count the card as one that can be pulled, or drop the preference and refuse on two.

### F48, low: on the Orin the root may be on one disk and the update on another
`arch/aarch64/selfup_tegra.rs:110-126`

- The code asks only whether a root was found, not whether it is on the disk mounted as `fs`. `SdMmc` is among the surveyed sources.
- Booted from the microSD with a planted stick in the global slot, the veto opens. `UPDATE.PAK` is applied to the stick, and the board reboots once. The machine's own disk is not changed.
- This is F44's cause in another place. CHOSENONEBIT names the log and the pairing store, not this writer.
- **Fix:** refuse unless the root's source is the same device as `fs`, and add this writer to that row.

### F49, low, latent: what the pairing merge leaves
`fs/holocron.rs:619`, `:1045`, `drivers/ehci/btbond.rs:57`, `:232`

- A pairing removed before the load is not remembered as removed. If the file holds it, it comes back.
- The merge fills up to 8 records and does not know the Bluetooth limit of 4.
- Pairings made before the load carry a low `seq_used`, because the counter had not been read yet. The least-recently-used eviction would then drop the newest pairings first.
- No product code stores a pairing yet, so nothing happens today. It should be settled before the first caller.

## The five kernel-wall raises

The registry classes all five files APP-DEBT, so no raise turns anything into kernel code. By what was added:

| File | Added | What it is |
|---|---|---|
| `fs/unafs.rs` | 668 | Kernel work: the bind refusal |
| `fs/bootdisk.rs` | 49 | Kernel work: a found root is marked |
| `arch/aarch64/selfup_tegra.rs` | 162 | The check order is kernel work, inside an updater that is owed to ring 3 |
| `fs/holocron.rs` | 1263 | App code: keyring record merging, and a fixture leg |
| `install/selfinstall.rs` | 1869 | App code: the installer's source choice and its wording |

So two raises let app code in, about 3.1 KB of the 4.0 KB. Both rows say the ring-3 move is owed. If the ruling is that debt files take only kernel work, the `selfinstall.rs` raise is the one to question. The new `none_chosen` item, marked kernel, is right.

## Not read

- Any serial log behind the ledger's QEMU lines.
- Stack and lock safety of the survey this early in the Orin's boot. It is one more reason for the board run.
- Whether the installer can be reached from the unreadable-store screen.
- `install/clone.rs` and the grant code, which this delta does not change.
