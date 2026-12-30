# REVIEW 71af9c682 (exec-join, delta 5d118eed8..71af9c682)

Read by sha only. Nothing was built, booted or run. Paths are under `unaos/crates/kernel/src` unless said. "Lane" results
below are the ledger's own, not mine.

## Verdict

**This tip may go to the remote.** No finding lets one person reach another person's stick, a fixed disk or the system's
disk in ordinary use, and none loses data that was reported saved to the person. Two conditions, neither a code hold:

1. F56 goes into the queue with the push. SR10502 says a program may not write the kernel-only names on the stick; by
   reading, a rename reaches two of them, so that sentence is wrong until F56 is fixed.
2. F57 to F60 are recorded as open.

It is not a statement about metal: nothing of this delta has flown, and the Orin parts were only type-checked (SR10499,
SR10501).

## Status of the earlier findings

| Finding | State | Why |
|---|---|---|
| F50 pairings of one disk over another's | closed | `fs/holocron.rs:931-944` starts over when the disk changes and merges with that disk's file; `flush_if_dirty` `:1191,1195` refuses while not loaded or while the disk has moved; `sysdisk.rs:202` mounts only the remembered disk. The late-root case was not run (LATEROOTLEG) |
| F51 Orin update refused, serial only | closed by reading | `bootdisk.rs:3398` picks by the loader's serial; the refusal goes to the shell and a dialog (`selfup_tegra.rs:113-122`). No Orin boot |
| F52 disks open while accounts are unreadable | closed | `users.rs:5652` calls `decided()`. Not run with a fixed disk |
| F53 install source swapped | closed | `bootdisk.rs:3444-3457`: the token has name, serial, size and attach number, asked again after the read and before the target write. Stated limit: a fixed disk swapped for a same-size copy |
| F54 asking opened a disk | closed | `sysdisk.rs:144` changes no state |
| F55 Orin boot probe could write | closed by reading | `main.rs:2604` uses `unafs::view_on`, whose device is read-only. No Orin boot |
| OWNFILESNOSLOT | **partly** | Pairings: closed, `block::info()` is gone from the flush. Log: closed only for builds without `unafs`. `flight_recorder.rs:438` still returns on an empty global slot when `unafs` is built in, so such an image with a FAT root on a card or SATA disk keeps no `UNAOS.LOG`. A UnaFS root has its own log. The queue row says CLOSED; it should name this case |

## The five hunts

**1. Programs writing the person's own stick** (`vfs.rs:1592-1620`, `5578-5587`)
- Fixed disk: no. `disk_admin` is `Some` for a fixed or unknown kind, and `own_stick` returns false, administrators too.
- Another person's stick, or the last person's: no. `bind_check` is asked first and needs `Bound(this person)`; the desktop
  rule also needs them to be the session.
- Kernel-only names (`USERS.DAT`, `USERS.NEW`, `UNAFS.ATR`, `HCRON`): refused for create, write, truncate, unlink, mkdir and
  as the source of a rename. **Not refused as the target of a rename: F56.**
- `HOME`: any name under it on the person's own stick, as their desktop may.
- `KERNEL.ELF`, `EFI`, `UNAOS.LOG` on the person's own stick: writable, as from the desktop. This follows from the seat
  decision. A person should know that any program they run can change a bootable stick they have plugged in.
- Stick with this machine's accounts store: left out, but the test fails open: F58.
- aarch64: nothing new opens. `removable::owns` is false there (`removable.rs:109-112`), USB disks are attached as fixed.

**2. The next person's sign-in**
- Native programs are ended before the stamps go. Open objects carry the principal that opened them, and each write asks
  again (`vfs.rs:5814-5816`), so the last person's handle is refused in the next session although the instance number is
  unchanged. Mapped pages are written through the same door.
- Two exceptions. A write to a file already unlinked but still open is not asked again (`vfs.rs:5815`, `named` false); it can
  only change that file's own clusters. A read through an open handle never asks the binding (`openobj.rs:454`). Both need a
  Linux program that outlived the 2 s bound of `end_for`. It then keeps reading files it already had open: F60.
- No cached grant was found: the binding is looked up at each ask.

**3. Log Out with a write in flight**: F57 and F59. A refused write returns an error to its caller. I found no path that
tells the person "saved" for bytes that were refused.

**4. Remembered disk for pairings**: holds, see F50. A failed read is not taken for an empty store (`holocron.rs:969-977`).

**5. Late root and `UNAOS.LOG`**: the log starts over whole on the new disk, the old one is not written again, and an earlier
permanent failure is retried. One narrow race: F61. The move was not run in any lane (LATEROOTLEG).

## New findings

**F56, medium. A rename can make a kernel-only name on the person's stick.**
`MountTable::rename_by` asks the source, then only the receiving directory (`vfs.rs:867-868`). `FatBackend::rename`
(`:1746-1750`) authorizes `from` only. The Linux door asks the target with `Intent::Create`, which is the nearest existing
parent (`arch/x86_64/linuxabi/sys.rs:882`, `pathauth.rs:218`). `machine_store_wall` covers the root volume only.
So `mv X /volumes/S/USERS.DAT`, or a folder renamed to `/volumes/S/HCRON`, is admitted. Before this delta the FAT mount
refused every person's program, which hid the gap. The desktop has it now too: `Actor::hand_of` (`pathauth.rs:1192`) falls back
to the person's own principal when the target is refused, and that principal now passes.
Limits: an existing file is not replaced (`exists`), only the person's own stick is reached, and this boot does not use the
planted file. A later boot from that stick would read it as its accounts or pairings.
Fix: in `FatBackend::rename`, refuse a non-kernel principal when `kernel_only(on_volume(to_rel))`, or ask
`authorize_write(to_rel, Enter)`. Add a GLASSAUTH leg that renames to `USERS.DAT` and to `HCRON`.

**F57, low. Changed mapped pages of a Linux program are lost at Log Out on a stick, and only serial says which file.**
`users.rs:1038` clears `SESSION_UID` and unbinds the disks before `linux_end_for`. The write-back at the end of the run then
gets `Denied`, which counts as `Gone` (`filewait.rs:42-54`), and `Home::tell` shows nothing because the session is over
(`vm.rs:724-745`). The person sees only the general toast that unsaved work in Linux programs is lost. Files written with
`write` are not affected. SR10498 says the programs end first; for Linux programs that is not the order.
Fix: end the Linux programs before the session principal and the bindings go.

**F58, low. The accounts-store test in `own_stick` fails open.**
`vfs.rs:5583` uses `mount_source(..).is_ok_and(..)`: a busy or failed mount reads as "not the accounts disk".
`desk_admits` (`:6088`) has the same shape, and then answers as for an ordinary stick, where every `/HOME/<name>` is the
session's to write. It needs the accounts on a removable FAT that is also listed under `/volumes`, two failed mounts in a row,
and then a good one. `USERS.DAT` and `HCRON` stay refused. Whether the accounts disk can be listed there while it is not the
boot volume was not settled.
Fix: an error answers "refuse" in both places.

**F59, low. Log Out can put the clean mark on a stick while a write is under way.**
`removable::settle` (`removable.rs:924-933`) takes no volume lock, and `OPEN` is still true (`sysdisk.rs:106-114`). A Linux program left
at the 2 s bound can be inside a cluster allocation: `flush` sets the clean mark, the disk then closes, and the rest of that
write is refused. The stick can hold lost clusters under a clean mark, with `-> safe` on serial. The next mount does not
check it. Also, an `unsafe` answer goes to serial only.
Fix: take the volume lock for the flush, with a bound; when it is not had, leave the disk marked dirty and tell the person.

**F60, low. A read through an open handle does not ask the binding** (`openobj.rs:454-468`). See hunt 2. The missing check
is older than this delta; what is new is that the stick now passes to the next person without a replug.
Fix: ask `volbind::check` for the pin's principal in `fat_now`.

**F61, low. A stale log flush can use the old file's position on the new disk.**
`write_log` (`flight_recorder.rs:401-418`) loads `LOG_MOVES`, then `LOG_FIRST`, then mounts. `service` raises `LOG_MOVES`
(`:462`) before `follow()` (`:463`), and `LOG_FIRST` keeps the old value until the new reservation is done. A second caller
that loads the new count and the old position, and mounts after `reserve_log` has latched the new volume, passes both checks
and writes the old position on the new disk. The window is very narrow and needs two callers of `service`; an `unafs` image
has the worker gate.
Fix: set `LOG_FIRST` and `LOG_SIZE` to 0 before raising the count, and refuse a position below 2.

## Not read, not settled

- Whether a boot stick can also be listed under `/volumes` on a FAT-root boot.
- `fat.rs` name matching (trailing dots, short-name aliases) against `kernel_only`.
- Signing in over an open session without a Log Out: the first person's sticks stay bound to them, by reading.
- `fs/fat/replace.rs`, the fixture turns (SR10505, SR10506) and the registry sizes were skimmed only. `blkbusy` taking the
  disk turn is the last commit and was only type-checked, by the ledger.
