REVIEW: PASS WITH CONDITIONS

Branch `exec-quarryprincipal` at e419fba33, base 25f18ff1c. By reading only, at that sha: no builds, no runs.
`K` = `unaos/crates/kernel/src`, `P` = `unaos/libs/sys/pathauth_core/src/lib.rs`.

Why not FAIL: every hole below existed at the base, where the shell wrote as the kernel everywhere. I found no file door
that this branch opens wider than the base had it. Conditions 1 to 3 should be met before landing, because the branch
also marks the HIGH row of `docs/SECURITY.md` closed.

# Findings, worst first

## 1. `dd` and `install <disk> <slot>` have no authority check (check 3, missed doors)

- `K/shell.rs:5733`-`:5763`. `dd of=<lba> byte=<n>` calls `block::write_block(lba)` and `dd if=<lba>` calls
  `block::read_block(lba)` on the default disk. The arm has no `line_actor`, no `admin_authority` and no session question.
  `block.rs:1387` guards which device is written, not who asks.
- Effect at the glass: a standard account can overwrite any 512-byte block of the default disk with one repeated byte
  (partition table, accounts store, another person's file), and can read the first 128 bytes of any block. That goes
  round every owner row. Which disk is "default" depends on the machine.
- `K/shell.rs:5635` sends `install <disk> <slot>` to `install_verb` (`:8424`), which calls `install_into` (`:8496`,
  `:8309`). In `shell.rs` the only `admin_authority` calls are for `stage` (`:5635`) and `snap` (`:7766`); in `install/`
  they are in `abimage.rs:727`, `selfinstall.rs:558` and `uninstall.rs:146`. None is in `partition.rs` or `instgui.rs`.
  So the partition install is not limited to an administrator. It exists only in images with `installdemo`.
- The gate cannot see either one: they use no mount table and no principal.
- My three measure rounds did not name these doors. That is my miss as well.

Fix: `users::admin_authority` for a person's line in both; a line of the serial wire stays the kernel.

## 2. C10 on fixed disks (check 1)

- `K/fs/bootdisk.rs:1398` mounts every other enumerated non-USB disk's FAT volume and attaches it as `Kind::Fixed`.
  `K/fs/volbind.rs:100`-`:117` binds every unbound instance to whoever logs in, and `:123` returns a fixed one to unbound at logout.
- `K/fs/vfs.rs:4688` then answers `mine = true`, and `P:1669`-`:1674` permits any path that `foreign_fat_read` (`P:628`)
  does not deny. That denies only HCRON and the USERS.*/UNAFS.ATR leaves.
- So any standard account may change `/EFI/BOOT/BOOTX64.EFI`, `/KERNEL.ELF`, `/APPS/*` and `/HOME/<other>` on another
  internal disk, if that volume is FAT and mounted. A later start from that disk runs that person's code.
- `docs/SECURITY.md` says "a medium bound to their session" and does not say this includes internal disks that belong to
  nobody in particular.

Fix: `Medium` admits `Kind::Removable` only; a fixed volume needs an administrator.

The rest of C10 reads closed:
- Boot FAT and accounts volume: own home only, the home folder itself excluded. Kernel image, `/APPS`, HCRON, another home,
  `.` and `..` refuse (`P:1666`-`:1667`, host test `P:1683`).
- No session, another session, or no bind instance: refused (`P:1662`, `vfs.rs:4688`).
- Name case: the FAT compare and the core are both ASCII case-blind (`K/fs/fat.rs:190`).
- Rename: the kernel's hand only if both ends are admitted (`K/fs/pathauth.rs:994`).
- Programs: I saw no caller of `desk_write` but `Actor`.
- When the root is native, the boot FAT stays closed to all by `bootfat.rs`.

What ran: the own-home rule on a FAT root (`fat-desk-own/-other/-root/-apps`). The `Medium` arm has a host test only
(the QUEUE row FATDESKSTICK says so).

## 3. `assoc <type> <app>` and the File Types pane write the machine's registry as the kernel (check 3)

- `K/fs/assoc.rs:509`-`:532` never asks for an `Actor`. `set_preferred_in` (`:488`-`:502`) creates and sets as `KERNEL_PRINCIPAL`.
- `K/video/settings.rs:3279` reaches the same write through `owe_cycle` and `view_service` (`assoc.rs:611`-`:621`).
- So one standard account chooses the default app for everyone. The typed form stores any string, and
  `appres::opener_of_preferred` (`K/fs/appres.rs:738`-`:751`) returns a string starting with `/` unchanged, without the
  `system_image` test it applies to signatures. I did not read whether the launch later refuses a program in another home.
- `fs/` is outside the gate, and K1 to K12 in `docs/SECURITY.md` do not name this. The text there, "every shell verb
  reach files through `fs::pathauth::Actor`", is not true for `assoc`.

Fix: an administrator for the machine's registry (or a per-person choice), and correct the SECURITY.md sentence.

## 4. The Trash on a FAT root is the kernel for anyone

- `K/fs/trash.rs:99`-`:109` returns `Actor::kernel()` when the root is not native, before asking who is there. `rm` comes this way (`:276`-`:277`).
- This skips the screen-up and nobody-there refusals, the unverified-home gate and the login generation. The path rules in
  `trash_core` (under the home, no `..`) are what is left.
- It is disclosed (R6, FATTRASHKERNEL), but the reason given there, that owner rows are needed, no longer holds: C10
  answers for the person's own home on FAT. `Actor::for_line()` / `upkeep()` should serve both roots.

## 5. `put_file_atomic` asks about one name and writes two

- `K/fs/pathauth.rs:972`-`:974` picks the hand for `path`; `K/fs/vfs.rs:4155`-`:4176` writes, renames and may unlink `<path>.new` with it.
- On the person's own medium, saving `/USERS` writes and removes `/USERS.NEW`, a kernel-only leaf. Harmless inside a home.

Fix: ask for both names.

## 6. The allow-list (check 2)

149 rows read. All but one are what their reason says, by reading.
- `probe_task` (`K/drivers/hda_play.rs:1479`, row 9) falls back to `Actor::kernel` when no handle was left, and `:1459`
  leaves none when the person was refused. The only caller is a test in `K/video/player.rs:1214`, so it is not a live
  hole; the fallback should be `Actor::refused()`.
- `df`: the kernel is used for sums only (`shell.rs:1504`). Fine.
- `stamp_owner`: "none" unless the actor is the kernel. Fine.
- `FixtureMark`: every road starts with `cfg!(feature = "witness")`, and `boot()` needs `tests-at-boot`. Inert in an image without `witness`.
- `Actor::upkeep`: the kernel for a fixture, the wire, a build without login, or the root session; else the person or
  refused. It is under `fs/`, so its callers have no rows.
- Scope: `fs/trash.rs` and `fs/assoc.rs` are findings 3 and 4, and the gate sees neither. Count `Actor::kernel`,
  `upkeep` and `KERNEL_PRINCIPAL` in those files too.

## 7. My 12 conditions (check 4)

| # | As built |
|---|---|
| 1 | In. `prtscr.rs:1399` `abandon` separates created, routed and raw; a denied create has no raw fallback |
| 2 | In. `prtscr.rs:645`-`:657` waits on `SLICING` or `IN_FLIGHT`; `:582` sets the flag before the job is parked |
| 3 | In. Ending mark by login generation |
| 4 | In. The frame is taken before the outcome is recorded; a late one answers Kept |
| 5 | In. Player, export, reel, poster carry the handle |
| 6 | In. `Send` is on `Actor`; the old wrapper is gone |
| 7 | In. `shell.rs:7837`, `:7886` ask as the caller |
| 8 | In. The dead task's wire mark is cleared when it is reaped |
| 9 | In. The shell's export starts with its own handle; bare starts are counted |
| 10 | In. Three outcomes, three notices |
| 11 | In. 2000 ms, and `docs/SECURITY.md` names the large-frame case |
| 12 | In as legs, with gaps: `ended-export` is a skip on FAT; the raised screen is a skip on native. Both have QUEUE rows. I read the printed legs, not all of `glasswit.rs` |

The six-mutation red run turned the matching legs red (14 holes). It ran at 24dcf5628, not at the tip.

## 8. Logout (check 5)

- Export first, then screenshot, one shared 2000 ms (`K/fs/users.rs:4785`-`:4807`).
- If the wait runs out: the job is not killed. Its next file call is refused because the login generation moved
  (`K/fs/pathauth.rs:881`), the partial file stays, and the next login says "kept". That notice is in memory only.
- `live()` is asked once per call, so a single long write already inside finishes after the logout, as the old person,
  into a file that person could write. It cannot start another. I see no road to the next person's files.
- Copy, remove, fetch, sound and video jobs are not waited for; each is refused at its next call.
- A session with uid 0 returns early at `:4786`: its export or screenshot is refused later rather than ended, and nothing is said.

## 9. Sentences (check 6)

Plain, on the whole. Three things:
- **Cut off:** `says()` (`K/fs/pathauth.rs:1321`) puts the whole file name before the reason. In a one-line place (Quarry's
  status line, the Quick Look card, the launcher line) a long name can push the reason off the edge. `says_dialog`
  (`:1326`) already cuts the name. I did not measure those widths.
- **May be untrue:** "the disk refused it" is the answer for every error not matched (`pathauth.rs:1202`), including ones
  that are not the disk. "it could not be done" would be true for all.
- **Not under the host fit test (`P:1077`):** `ops.rs:221`-`:223`, "The attribute wasn't changed" (`ops.rs:943`), "The
  version wasn't restored" (`ops.rs:1356`), "Hardware report failed" (`settings.rs:4900`), "Screenshot not saved"
  (`prtscr.rs:620`). The last fits its 56-character line with the longest standard reason (37 with the full stop).

## 10. The record

- PATHAUTH on the native root is UNJUDGED at the tip because of the Linux page-fill defect. The ledger says so plainly.
  It is not a pass, and should be run again once that fix is in.
- AHCIREGLOCK, UNWINDPOISON and LNXZEROPAGE are recorded as HIGH and are not in this diff. I did not review them.
- OVERLAYSLEAK says it may come from this branch: three of seven lanes leaked, one base lane did not. It is open.

# Not checked

The rest of the `glasswit.rs` bodies; pixel widths; how the FAT create path treats trailing dots or spaces; the launch
path behind a stored `/` opener; the graphical installer beyond a search for an authority call; aarch64 beyond reading
shared code; anything on metal.
