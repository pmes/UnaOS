# Review: exec-join a3fbcd8b3..a967fedaa (the no-root desktop rounds)

Read by sha with git show / git diff / git grep. Nothing was built, booted or run. Every statement below is a reading.
Paths are under `unaos/crates/kernel/src/` unless a longer path is given.

## Verdict

**Take it, with one fix first (F41) and one correction to a queue row that hides a small fix (F40).**
F37, F38 and F39 are closed. I found no road on which an ordinary machine with accounts stays stuck with writes refused.
The new hold does stop one real writer that runs before any root search: the Orin self-update (F41).

## F37-F39

| | State | Where at a967fedaa |
|---|---|---|
| F37 allow-by-default gate | **closed** | `fs/users.rs:5963` list, `:5973` `nobody_refuses`, called at `:3603`. `storm fat` asks at `shell.rs:6491`. My screenshot point in F37 was wrong: `video/prtscr.rs:1263` settles whose capture it is before panel or volume, and refuses without a session. |
| F38 view made writable | **closed** | `unaos/libs/fs/unafs/src/fs.rs:1563-1570` (view, poisoned map), `:5766` (before the device is lent), `:5823` (auto reopen stays off). `reload` and `reopen_writes` answer `MustRemount`; host legs for all four. |
| F39 what the read rule opens | **closed as a stated limit** | `fs/volbind.rs:134`, LEDGER SR10474 names the phone and files outside HOME. Behaviour unchanged. |

## 1. The write hold (SR10482)

**Can an ordinary machine get stuck?** Not found.
- Root found: `chosen()` at `fs/bootdisk.rs:609` (and `:603` for the locked keyed root, on the second ask; the first ask at `:603` stores the answer without it, harmless because the next caller sets it).
- Slow disk: the hold lasts until the walk finds the root. Log and pairing store latch nothing and ask again.
- Accounts on a second fixed disk: the seat publishes, `fs/users.rs:6012`. The hold never covers a fixed disk before `seat_desktop` (`bootfat.rs:386-388`), so the seat's own writes in `seat_adopt`, which run before `chosen()` (`users.rs:5668-5669`), pass. A removable disk is asked for accounts only when it is the root, and then `chosen()` is already set.
- Failing disk or read-only store: with a root found, already chosen. With no root and `Unreadable`, removable disks stay read-only and the pairings stay in memory until Retry succeeds. That is the safe side.

**Silent drops?** The mount says read-only with a reason (`fs/vfs.rs:1255`, `:1742`), `FatFs::write_veto` answers it (`fs/fat.rs:2360`), and the sector layer returns `Err(Unsupported)` (`bootfat.rs:267-274`). I found no writer that turns this into success. Only the first four sector refusals are said on the wire.

**Log and pairings if the step never settles.** Both are lost at power-off. The person is not told; the wire says it once.
- In a build with `unafs`, `log_waits()` is never reached: `bootlog::divert` returns first (`flight_recorder.rs:442`, `fs/bootlog.rs:70-86`). There the log waits for a native root, as before this delta.
- In a build without `unafs`, a boot whose root is not found no longer leaves `UNAOS.LOG`. That is the boot on which one wants the log. It follows from the rule; the LEDGER row should say it.

**Does an install pass?** The gate and the hold let it pass: targets are written below the FAT layer (`install/selfinstall.rs:310`, `install/partition.rs:769`). But see F42: the SSD install cannot run on that desktop for another reason.

## 2. `nobody_refuses` as the one gate

- `TABLE.loaded` is set in one place, `users.rs:5729`, and I found nothing that clears it. On a machine with accounts it is false only before the seat decides and while the store is unreadable. Both refuse, except for the five allowed actions. So making it false does not open anything beyond those five.
- It is true on the first-user form. There every action still gets leave ("no administrator yet", `users.rs:3606`), as before; the form covers the glass.
- `users::privileged()` (`users.rs:3580`) is a second door that is open before any login. Its callers change accounts; the ones I looked at need a loaded table.
- Roads with an effect that ask nobody: `snap list` (`shell.rs:7805`, `:7867`), `install ssd --dry-run` (`selfinstall.rs:562`) and the installer window's plan view (`video/instgui.rs:1194`). See F40.

## 3. Eject

Sound as read. `fs/removable.rs:400-410`: an unbound disk is nobody's, so `eject` is asked and allowed. The flush writes the clean bit only when this mount cleared it (`:584`), and it is cleared only when the write veto is silent (`:614-616`), so an eject on that desktop writes nothing. The root's disk is never in the list (`:215`). With no root found the kernel cannot know which stick it came from, so that stick can be ejected; only the mount goes.
Not followed: an eject while an install writes the same disk.

## 4. NOBODYUNAFSSTICK

**Yes, a plugged UnaFS stick can be written at mount there.** See F40. **`mount_view` cures the write, not the whole problem**, and there is a simpler cure.

## New findings

### F40 (medium) A person or program at nobody's desktop can make the kernel bind, and write, a plugged UnaFS stick
The bind takes the global slot, then the USB handle (`fs/unafs.rs:686`, `:711`), and opens with `UnaFS::mount` (`:3743`). That runs the reclaim drain, which is a commit when a queue was left (`unafs/src/fs.rs:1550-1551`). No part of it asks `bootfat`.
Roads without any authority: typing `snap` or `snap list`; `install ssd --dry-run`; key `i` in the installer window. The last two go through `install/unafsmirror.rs:59-63`, which binds whatever is there. The comment at `instgui.rs:1167` says that view writes nothing.
After the bind the stick is the shared native volume, writable for every kernel caller of `with_unafs`.

**The queue row's reason does not hold as I read it.** It says the boot disk's own UnaFS volume is mounted before its root is known. In `bootdisk::bind` the survey runs first (`fs/bootdisk.rs:1391`), `chosen()` is set inside it (`:609`), and only then does `bind_root` get `unafs_state`, which binds (`:1473`, `:1328`). The exception is the first walk of a locked keyed root (`:603`), and that volume refuses an ordinary mount anyway.

**Fix:** in `mount_on` or `bind_mount`, refuse a removable handle while `none_chosen()`. Return an answer that is not kept as a standing verdict, so the bind is tried again after `chosen()`. Check it against a late root on USB and against the Pi.
**`mount_view` instead:** it stops the drain and every later write. But the view would sit in the shared slot, and VIEWSHUT means it can never become writable. If a root is then found on that same disk, it must be dropped and mounted again at `chosen()`, or the system volume stays read-only for the boot.

### F41 (medium, new in this delta) A login image for the Orin refuses its own staged update
`selfup_service` runs in `tegra_early_stop` (`main.rs:2569`), before any root survey that I could find on that path (I searched `main.rs:2079-2569`). It mounts the global slot and asks `fs.write_veto()` (`arch/aarch64/selfup_tegra.rs:110-126`). With `login`, `CHOSEN` is still false. The boot stick counts as removable (`fs/fat.rs:2017`), so the answer is now "nobody chose this disk", the update is not applied, and the next boot refuses it again.
Only images with `login` and `selfup` together are affected; I did not find a lane that builds both.
**Fix:** ask `bootdisk::survey()` before the veto, as 72d074902 did for the fixtures. If the walk cannot run that early, take a `fat_unlock(Writer::Updater, ...)` once the payload's digest matches.

### F42 (low, older than this delta) "It can install" is not true for the SSD install
`install ssd --write` and the installer window clone the running volume. With no root, `running_source()` is `None` (`install/selfinstall.rs:212-217`, `:442`) and the install ends with "running volume not found"; nothing is written to the SSD. By then `:408` has already bound the stick (F40). `install <disk> <slot>` does write, but it lays the built-in demo tree (`install/partition.rs:954`).
**Fix:** say it in SR10474 and SR10480, and tell the person in the installer window.

### F43 (low) The witness lane does not cover the UnaFS build
`nobody_kernel` needs both writers to have waited (`fs/glasswit.rs`, `both_waited`). In a build with `unafs` the log never reaches `log_waits()`, so the `kernel-log` leg would count a hole although nothing is written. The green runs were therefore on a build without `unafs`, and F40 cannot show there.
**Fix:** in an `unafs` build judge the log by the missing file alone, and add a lane with a UnaFS stick that has a queued reclaim, comparing the image before and after.

### F44 (low) "Chosen" is one bit for all disks
Once any root is found, every disk is open to the kernel's FAT writers again. The pairing store and `UNAOS.LOG` mount the global slot, not the root (`fs/holocron.rs:716`, `flight_recorder.rs:360`). With a FAT root on a SATA disk and a stranger's stick in the global slot, they would still be written to that stick. The slot is closed to USB only for a boot from the internal card (`drivers/block.rs:3787`, `:3799`). This is older behaviour, but SR10482's title reads wider than what it covers.
**Fix:** let both writers name the root's source, or state the limit.

### F45 (low, latent) A late load drops pairings made while waiting
`load_once` replaces the table with the disk's records and clears `dirty` (`fs/holocron.rs:992-998`). A pairing put in memory before that is lost without a word. The hold makes that window long. I found no product caller that stores a pairing yet (`drivers/ehci/btbond.rs:222` has none), so nothing is lost today.
**Fix:** merge what is in memory over the loaded records.

### Nit
`users.rs:5977` says `reason=no-accounts` also while a store that has accounts cannot be read. "accounts-not-read" would be true in both cases.

## Not read
The body of `mount_refresh`, so what a shared `mount_view` does after a failed call; every caller of `privileged()` to its end; the search window's gate on a FAT root; the host tests beyond the new legs; the serial logs behind the LEDGER rows.
