# Review: exec-join, a7984acf0..5d118eed8 (code ends at e28e21c03)

Read by sha only. Nothing was built, booted or run. Line numbers are at 5d118eed8, paths under `unaos/crates/kernel/src`.

## Verdict

Nothing here blocks the join. F47, F48, F49 and CHOSENONEBIT (F44) are closed. F46 is closed on x86 and partly on the Orin (F55).
F50 should be fixed before any product code stores a pairing. F51 should be settled before the Orin's update is relied on. F52-F55 are low.

The per-disk rule has not run on a boot that had a chosen disk: no boot since the change wrote the log or the pairings to one. The queue says so (CHOSENDISKLEG). That lane should run before metal.

## State of the earlier findings

| Finding | State | Why |
|---|---|---|
| F46 card in the SD reader opened | partly | Closed on x86: `bind_unheld` asks `sysdisk::may_bind` for every handle (`fs/unafs.rs:7675`, `fs/sysdisk.rs:141`). The ledger gives a QEMU run at e28e21c03, card image unchanged. I did not see the log. One Orin road goes past it: F55. |
| F47 install source picked by the machine, named too late | closed by reading | A person names it, and the confirm screen shows it. An unreadable disk stops the install. Nobody installs while accounts are unread. The ledger gives host tests for the rule. Low leftovers in F53. |
| F48 Orin update from another disk | closed by reading | Source and target are the root's disk (`arch/aarch64/selfup_tegra.rs:112-122`). Never run. The new refusal has a cost: F51. |
| F49 pairing merge leftovers | closed | Removals are remembered, the limit is four, held records are stamped newest (`holocron_core/src/held.rs`). The ledger gives four host tests. |
| F44 / CHOSENONEBIT | closed by reading | The state is per disk, and both kernel files go through `sysdisk::mount`. F50 is what remains around a change of disk. |

## The six questions

### 1. Can a signed-in person be refused a write to their own stick or second disk?
**Not by this rule.** `held` is false whenever a session is open (`wholefile_core/src/sysdisk.rs`). A stick listed read-only before the sign-in is listed again, because the sign-in moves the mount table. A stick that came in dirty is mounted again with its check (`fs/removable.rs:918`). Older refusals still apply: the sacred boot FAT, a read-only card build, exFAT.

### 2. Can a kernel bookkeeping file still land on a disk not chosen for it?

| File | Where it goes |
|---|---|
| Pairings, `UNAOS.LOG` | The root's disk, else the accounts' disk, else memory. Two gaps: F50 and question 4. |
| Accounts, store id, home records | The pinned store volume, checked by fingerprint (`fs/users.rs:2821`, `:6077`) |
| Preferences | By path, in the owner's own folder, through the mount table |
| Trash records | By path, through the mount table. I did not trace which volume each record goes to. |
| Shell history | Memory only, cleared at Log Out (`shell.rs:2504`, `:2525`) |
| `UNALOG.BIN` | Only on a card that is not left out (`fs/fat.rs:4465`). A card a person used while signed in is not left out, so the comment "not the system's disk" is stricter than the test. |
| `UNAFS.ATR` (aarch64 owner rows) | Still the global slot. It describes files on that same volume, so I do not count it as misplaced. |

### 3. Does a sign-in open the disks for the next person, or before the first sign-in?
- **After a restart: no.** The state is in memory and starts closed. Before the accounts question is answered, only disks that cannot be pulled are open.
- **After Log Out: at this layer, yes, until the disk is pulled.** That is the stated intent. The kernel's own two files do not follow it. The per-person check on a stick (`volbind`) is a separate layer that this delta does not change. The next person's own sign-in would open the disks here anyway.
- **The text is narrower than the code.** The ledger says a disk stays open once it "was written to". `held` marks it when anything asks whether it may be written (`fs/sysdisk.rs:131-136`): F54.

### 4. Images without login: can a write go to a wrong disk before a root is found?
**Yes, as before.** `source()` answers the global slot until then (`fs/sysdisk.rs:157`). On x86 the root is searched at the start of the same pass, so the window needs a root that is found late: a slow disk, or a silent one the search waits for.
- `UNAOS.LOG` is created on the disk in the global slot. When the root then appears on another disk, the recorder refuses to follow (`flight_recorder.rs:402`), and logging stops for that boot. Before this delta it went on in the wrong place.
- Pairings: F50.

### 5. Can `--from <token>` name the target, or a disk that changed?
- **The target: no.** It is left out of the list, under the global slot's name too (`install/selfinstall.rs:217`), so its token answers "not there any more".
- **A changed disk: refused** when the slot or the volume serial differs. The list is read again at the write. A bit-for-bit copy in the same slot passes: F53.
- With the root found, any token is refused, and the running system's disk is used.

### 6. Can the Orin refuse a legitimate update forever?
**Yes: F51.**

## New findings

### F50, medium once pairings are stored, latent today: the pairing store can be read from one disk and saved over another's
`fs/holocron.rs:913`, `:1184`, `fs/sysdisk.rs:152`

- `load_once` latches after one read. Every flush asks `source()` again, and nothing compares the two disks. The flight recorder does compare.
- **With login:** this kernel is on no disk and the accounts are on a FAT card. Pairings load from the card. Someone plugs in a stick that carries this same kernel. The search runs again, the stick becomes the root, and the next save goes to the stick, over its own pairings. The card is no longer updated.
- **Without login:** the same between the global slot and a root found late.
- No product code stores a pairing yet, so there is normally nothing to save.
- **Fix:** remember the disk the store was read from, and save only there. Or read and merge again when `source()` changes.

### F51, medium: an Orin with UnaOS on both the stick and the microSD never updates
`arch/aarch64/selfup_tegra.rs:112-121`, `main.rs:2569`, `arch/aarch64/sdmmc_tegra.rs:2521`

- The microSD installer copies the boot stick's files, the kernel included. With both in, the kernel is on two disks and every update is refused, on every boot. On an image with both features the installer runs just before the updater, so this starts in the same boot.
- The way out is to pull one disk, and only the serial wire says so. Starting from the microSD alone helps only in a build with `sdwrite`; without it that card is read-only (`fs/fat.rs:742`, `drivers/block.rs:2529`).
- The no-root refusal ends when the kernel is found on a later boot. If the kernel never is on a FAT disk, it is permanent. That now includes images without login, which used to update from the global slot.
- **Fix:** when several disks match, take the one whose volume serial the loader reported. `bootdisk.rs:3244` already uses that serial for the root. The loader code that reads it is shared by both architectures; I did not check that the kernel has it this early on the Orin. Also tell the person on the screen.

### F52, low: a disk that cannot be pulled stays open while the accounts cannot be read
`fs/sysdisk.rs:93`, `:137`, `fs/users.rs:6020`, `:6041`

- `decided()` is called for the desktop and for published accounts, not for the "accounts cannot be read" screen. While that screen is up, a card in the SD reader or a second SATA disk is not held for FAT writes.
- I found no product writer that uses this. Test fixtures can.
- **Fix:** count that screen as an answer, or treat the reader's card as one that can be pulled.

### F53, low: leftovers in the install source
`fs/bootdisk.rs:3420-3445`

- The token is slot plus a 32-bit volume serial. Two sticks written from one image have the same serial, so swapping them in one slot is not noticed. Adding the disk's size and, for USB, its attach number would catch most swaps.
- The disk is chosen, then mounted again for the copy (`selfinstall.rs:458`, `:472`). A swap between the two is not seen.
- Any disk without 512-byte sectors counts as unreadable and stops the install. A built-in disk like that, or a failing one, cannot be pulled, so nobody's desktop can never install there. If that is the decision, the screen should say what to do.

### F54, low: asking is recorded as writing
`fs/sysdisk.rs:127-138`

- `held` is a question that also changes state. Listing a dirty stick or building the mount table during a session can mark a disk open that nobody wrote to.
- The effect is limited by question 3. Either correct the ledger text and the comment at `:40`, or mark the disk in the write path only.

### F55, low: on the Orin the microSD's UnaFS volume is still mounted at boot without the rule
`main.rs:2604`

- The boot probe calls `mount_on(SdMmc)` directly, not through `bind_unheld`. In a build with `sdwrite` the card can be written, and a mount can drain a queued reclaim. So a stranger's card can be written before anyone signs in.
- **Correction:** my review of a7984acf0 said the block layer refuses writes through that handle. That holds only without `sdwrite`.
- **Fix:** ask `sysdisk::may_bind` first, or use the read-only view.

## Kernel wall

- `fs/sysdisk.rs` (new, KERNEL, 3603 bytes) is kernel work. So are the small raises in `fat.rs`, `removable.rs` and `selfup_tegra.rs`.
- `video/install3.rs` (+1897) is app code. So is most of `fs/bootdisk.rs` (+2279): it lists install sources for the installer, in a file whose kernel part is meant to stay. It belongs with the SELFINSTALLOUT row.
- `holocron.rs`, `selfinstall.rs` and `unafs.rs` shrank. `holocron_core` grew by 4138, outside the kernel file.

## Not read

- Any serial log behind the ledger's QEMU lines, and the host tests' output.
- `volbind` and the path door beyond what the earlier reviews covered.
- The test fixtures' own writes to the global slot.
