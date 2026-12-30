# REVIEW a3fbcd8b3 — exec-join, delta a9a130bd0..a3fbcd8b3 (five commits)

Read by sha only. Nothing was built, booted or run: everything here is a reading of the code.
`K` = `unaos/crates/kernel/src`, `U` = `unaos/libs/fs/unafs/src`. All lines are at a3fbcd8b3.

## Verdict

**Go forward.** Nothing here blocks the join. F29, F31, F32, F34 and F36 are closed, F33 is closed as a written limit, F30 is
partly closed, F35 is open and queued. Three new findings, all low.

Before a flight that relies on nobody's desktop, run the boot that QUEUE NOBODYDESKFLY asks for: that desktop has only been read.

## Status

| Finding | Status | Where |
|---|---|---|
| F29 second volume read as failing | closed | `U/fs.rs:1540-1563` (the drain is only in `mount_keyed`), `K/fs/unafs.rs:8447` |
| F30 desktop with no sign-in | partly | `dd` and `owner` refused: `K/fs/users.rs:3603`, `:5964`. Accounts on a USB disk still lead to this desktop; now a stated choice, and the disk is named on the wire only (`:5976`). Remaining roads: F37 |
| F31 store id 0 | closed | `K/fs/users.rs:4581-4597` asked at `:622` and in `flush_unafs`; owed is set at `:5732`, settled at `:5769`, before `half_gone` at `:5770` |
| F32 fsync failed on every disk | closed | `K/fs/fat.rs:7018-7035`; `K/arch/x86_64/linuxabi/vm.rs:1074-1087`; busy keeps the entry, `fat.rs:6980`. Its remaining limit: see question 3 |
| F33 planted card | closed as a written limit (LEDGER SR10460). The row cites no R-id; if this needs the owner's ruling, it is still owed | `K/fs/fat.rs` `removable`, unchanged |
| F34 no wait, newer volume unnamed | closed | `K/fs/users.rs:5878-5880`, `:5884-5887`, `:5903`; `unaos/libs/fs/wholefile_core/src/seat.rs:822-826` |
| F35 bitmap-face word | open | `K/video/text.rs:472` unchanged; SR10478 and QUEUE FONTLOCKBUSY hold the cure |
| F36 `heldhome` outside the turn | closed | `K/fs/heldwit.rs:107`, `:116`; `K/tests.rs:119` |

## 1. `UnaFS::mount_view`

**Does it write?** I found no road on which it does, as the kernel uses it.
- `open_committed` only reads (`U/fs.rs:1566-1637`). Every public change stops at `standing_gate`, because the instance is
  `Poisoned` (`:1883-1886`), and it stops before the owed flush (`:1878-1879`).
- Under that, the kernel's device refuses each sector write (`K/fs/unafs.rs:268`, `:307`, `:354`).
- Dropping the view sends one cache flush to the disk (`U/fs.rs:6187-6193`). `K/fs/unafs.rs:373-378` does not ask `own_disk` for
  it. A flush carries no data of ours. "Writes nothing" is still true, "sends nothing" is not.

**Stale or half-reclaimed data?** No. The drain is one commit (`U/fs.rs` `reclaim_drain_inner`), so the committed root is either
before it or after it. Before it, the queued blocks are only still counted as used. The view takes the newer valid root record,
by the same `read_active` as an ordinary mount, and passes the same checks. A torn newer record falls back to the older root,
again as an ordinary mount does.

**Can a later ordinary mount be confused?** No. Nothing on the disk changes, the queue is left whole, and the view shares no
state with another instance. The next ordinary mount drains it.

## 2. Nobody's desktop

**A home folder:** I found no road left.
- Files through the mount table: `K/fs/volbind.rs:139` refuses HOME, set-aside homes and any path with `.` or `..`.
- The older open call of programs has its own gate, which denies "another-home" for `anon`: `K/arch/x86_64/syscall.rs:13306`,
  `K/arch/aarch64/syscall.rs:9189` and `:29115`.

**An accounts file:** none left. `kernel_only` is asked on both roads, before any lookup.

**A raw disk:** `dd` is refused. Two roads remain: the installer, which is stated, and `storm fat` on a Pi (F37).

**What "it can read a plugged disk" opens.** Before this delta `anon` was refused everything on an unbound removable disk. Now
anyone at the screen, and any program started there, reads every file on it outside HOME, HCRON and the kernel's own leaves.
That includes personal files that lie elsewhere on the disk, and the un-asked stick that holds this machine's accounts. It
opens only instances that are `Removable` and `Unbound` (`volbind.rs:138`): not a fixed disk, not one bound to a session, not one
whose session ended. It opens a phone too (F39).

## 3. F32's limit: a swapped card

The limit looks unreachable in one boot. `identify`, which starts a card, has one caller, `bring_up` (`K/drivers/sdhc.rs:3344`), and
that is called only from `probe` (`:3453`), at PCI init. I found no other place that starts a card. A card put in later has not been
started, so its reads and writes should fail and the held-back entry cannot reach it.

It becomes real on the day the driver learns to take a new card. The cure named in SR10476, the volume's serial, would then be
too weak: two cards written from one image have the same serial and the same first clusters. The card's own identity number (CID)
tells them apart. Dropping the entry when a card is started again is simpler still.

## New findings

### F37 — low — "it writes none" is not the whole of it
`K/shell.rs:6481`, `:6957-7000`, `:7043-7086`; `K/fs/users.rs:5964`; `K/video/prtscr.rs:937-946`.

- On a Pi, `storm fat` asks `line_admin("storm fat")`. That is not in `NOBODY_NEVER`, so the leave gives itself. It makes, grows and
  deletes its own file on the plugged stick. On a stick with no FAT it writes one raw sector, only if blank, and puts it back.
  The commit's list of what keeps that leave does not name it.
- A screenshot is filed on the USB stick by the kernel. That is an old, listed road (K8), but it is a write.

Neither reaches a person's file. Fix: refuse everything on this desktop except a short list of allowed actions (install and its
boot FAT writes, eject, and so on), so that a new verb is refused until someone adds it. Say the screenshot in SR10474.

### F38 — low — the view's "ever" rests on the caller
`U/fs.rs:1554-1563`, `:5801-5808`, `:5812`, `:1871-1874`.

`reopen_writes`, `reload` and `set_auto_reopen` are public and turn any closed instance back to `Settled`. On a view opened over a
device that takes writes, one such call makes it an ordinary writable mount of somebody else's volume. The kernel's one caller
calls none of them and its device refuses writes, so nothing is wrong today. The new host test does not try these calls. Also,
`mount_view` leaves the refcount map as loaded, where `read_gate` poisons it (`:1984`).

Fix: a `view` flag that `reload` refuses, the map poisoned, and one test line for each of the three calls.

### F39 — low — a phone is opened to nobody's desktop, and the ledger says "camera"
`K/fs/ptpfs.rs:252`, `:155`.

`Key::Ptp` is any PTP or MTP device, so a phone that is plugged in and unlocked can be read by whoever stands at the screen. Writing
to it stays refused by the bind (`:263`). Fix: leave MTP sessions out of `nobody_reads`, or state it in SR10474.

## Not read, not known

- No capture was opened. The QEMU and host results in SR10472 to SR10477 are the builder's.
- The commit's trace was checked against the gates named above, not verb by verb. The app code behind Quarry, search and the
  viewers was not read again; I relied on `Actor::person` and the list in `glassauth-allow.txt`.
- The driver's error-recovery paths in `sdhc.rs` were searched for a second `identify`, not read line by line.
