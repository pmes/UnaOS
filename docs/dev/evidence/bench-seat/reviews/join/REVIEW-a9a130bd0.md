# REVIEW a9a130bd0 — exec-join, delta 157e5a592..a9a130bd0

Read by sha only. Nothing was built, booted or run: every finding below is a reading of the code, not an observed failure.
`K` = `unaos/crates/kernel/src`, `W` = `unaos/libs/fs/wholefile_core/src`. All lines are at a9a130bd0.

## Verdict

**Go forward.** F21 to F28 and F11 are closed. F2 is partly closed, by its own stated limit. No finding here blocks the join.
Fix **F29 and F30 before a flight that has a second disk with accounts or a USB-only machine**. F31 is a small order mistake
in the new half-row code.

## Status of the earlier findings

| Finding | Status | Where |
|---|---|---|
| F21 every disk asked, no planted stick | closed (it completes F1 for disks that can be pulled; the card slot is F33) | `K/fs/users.rs:5313` names, `:5347` sources, `:5361` volumes, `:5386` `rung_asked`; `W/seat.rs:95` `asked`; `K/fs/fat.rs:2017` `removable`; `K/fs/users.rs:5318` the four-disk assert |
| F22 store id written to the first disk | closed | `K/fs/users.rs:2820-2832` (pin, else the root's rung for a native seat, else NoDisk), `:4533-4534` (no mirror for a native seat), `:4565` |
| F23 `include!` of a WITNESS file | closed | `unaos/scripts/kernelwall-check.py:1570-1574`, plant `:2310`, non-literal `:1775` |
| F24 refused entry dropped in silence | closed; what it costs is F32 | `K/fs/fat.rs:6974-7010`, `:7014-7024`; `K/fs/fat/replace.rs:2597-2601` |
| F25 a failing fixed disk held setup for good | closed; edges are F29 and F34 | `W/seat.rs:808-811`, `:839`, `:1018`; `K/fs/users.rs:5832-5860` |
| F26 `homes` job ran without its mark | closed | `K/shell.rs:9618-9624` |
| F27 panic edges | closed | `K/video/panicscreen.rs:49`, `:119`, `:132`, `:330-331`; guard page `:295-305`, armed at `K/arch/x86_64/stackguard.rs:350`; `K/fs/unafs.rs:5191` |
| F28 dead fixture kept its turn | closed | `K/tests.rs:118-127`, `K/fs/mod.rs:238-239` |
| F2 fsync | partly: the size and entry are covered (`K/arch/x86_64/linuxabi/vm.rs:1073-1076`); pages another program mapped are not (stated in SR10442) | |
| F11 half-made first user | closed; the save it makes has F31 | `K/fs/users.rs:277`, `:522-532`, `:707`, `:5739-5741`, `:5748-5777` |

## New findings

### F29 — medium — a healthy second UnaFS volume can read as a failing disk, and the first-user form then opens beside its accounts
`K/fs/unafs.rs:8446-8447`; `unaos/libs/fs/unafs/src/fs.rs:1616-1618`, `:5995-6012`; `K/fs/unafs.rs:268`, `:354`.

`read_beside` sets `ro = true` on the device and then calls the ordinary `UnaFS::mount`. That mount drains a pending reclaim
queue, and the drain writes and commits. On the read-only view the write is refused, so the mount errs and `of_fs` answers
`Failed`.

1. Power is cut on disk B after a snapshot drop queued its blocks and before the drain committed. Disk B holds accounts.
2. The machine starts from disk A, whose store is empty.
3. Disk B answers `Failed` on every ask. After 12 tries it is given up (`W/seat.rs:810`) and the first-user form opens.
4. Disk A now has a user, so the found-root branch takes A at once (`W/seat.rs:993`). B's accounts are not asked for again.

The person is told "A disk in this computer cannot be read", which is not true of this disk.

Fix: a mount that skips the drain on a read-only view (as it already does for unknown ROCOMPAT bits), and a host test with a
queued entry and a device that refuses writes.

### F30 — medium — with no root found, accounts on a USB disk are skipped and the desktop opens with no sign-in
`W/seat.rs:1007-1039`; `K/fs/users.rs:5401`, `:5909-5917`, `:3163`.

When the root pass settles with no root, every USB rung answers NoDevice, because it is removable and is not the root. If the
machine has no fixed disk with a FAT or UnaFS volume, the fold gives `DESKTOP`. Before this delta the first USB disk was
rung `global`, and a store on it gave the login screen.

The normal USB-only machine is not affected: it starts from the stick, the stick is found as the root, and `is_root` lets it be
asked. The case needs a stick whose kernel file does not match the running kernel, or a kernel loaded from elsewhere
(network, or QEMU virt, where no disk carries this kernel). The line on the wire says "no accounts store on any disk", which
is then untrue, and nothing is said on the glass.

I did not trace what a desktop with no session may reach, so the size of the exposure is open.

Fix: in the no-root fold, a removable disk that holds accounts must not lead to the desktop. Stop at the accounts screen with
its own cause, or offer sign-in only. Never offer it as a place for a new store.

### F31 — low — removing a half row saves the accounts file with store id 0
`K/fs/users.rs:5739-5743`, `:5755`, `:464`, `:4495`.

`half_gone` calls `flush` before `STORE_OWED` is set and settled. `serialize_into` writes `store_id()`, which is still 0. The
id in memory is right afterwards, because it comes from the image read earlier, and the next save repairs the file. If the
machine is shut down before the first account is made, the next boot reads id 0:
- FAT store: the mirror in `HCRON/STOREID` gives the id back, if it is there.
- Native store: no mirror is written (`:4533`), so a new id is drawn. Records bound to the old id then read as another store's.

Little is bound at that point, so the harm is small.

Fix: settle the id first, then remove the row.

### F32 — low — one card entry that cannot be written makes every fsync on every disk fail
`K/fs/fat.rs:7014-7024`, `:6979`; `K/fs/fat/replace.rs:2597-2601`.

There is one held-back entry for the whole machine, and `settle_dirent` settles whichever is there. An entry with a known
first cluster now stays until it lands. So with a card that is pulled or failing:
- fsync of a file on SATA or UnaFS answers -EIO, for every program, until the card answers or the machine restarts;
- every other grow on that card fails with the first file's error.

A card that is only busy also gives -EIO, where the page half of the same call waits.

I found no code in the SD driver that drops the entry when a card changes. A different card is guarded only by the first
cluster at the same slot (`fat.rs:6991`), so a match by chance would be written.

Fix: pass the file's own source and slot to `settle_dirent` and answer only for that; retry on busy; compare the volume's
serial before the write.

### F33 — low, needs a ruling — a card planted in the machine's own slot still becomes the accounts
`K/fs/fat.rs:2016-2019`; `W/seat.rs:785-789`, `:986-990`.

The rule calls the card slot built in, though a person can put a card in it. On a machine with no accounts yet, a card that
carries a USERS.DAT gives the login screen. With a FAT root it is also pinned as the writable store. That is the F1/F21
scenario with a card in place of a stick. A machine that has accounts on its root is not affected.

The code follows its written rule. Whether the rule should cover the slot is the owner's decision.

### F34 — low — two gaps in "cannot be read, so it is named and passed over"
- `K/fs/users.rs:5838-5855`: at the form the three tries run back to back with no wait, where the boot takes 12 tries one
  second apart. A disk with accounts that arrives after the form and is still starting can be passed over at once.
- `W/seat.rs:822` and `K/fs/users.rs:5841`: `Foreign` is skipped without being named. For a FAT rung that is right. For the new
  volume rungs it also means "a UnaFS version this build cannot open", which may well hold accounts.

Fix: space the tries by `CADENCE_MS`; for volume rungs treat Foreign as unread, so that it is named.

### F35 — low — the busy font lock's paint fault is now seen by no test and stands in no queue
`K/video/text.rs:472-488`, `:464`, `:994-997`; `K/video/settings.rs:4291-4295`; `docs/dev/QUEUE.md:261`.

Narrowing the box is right for the ring: the other stops already had one. But the reading in SR10470 describes a real fault on
the glass. A word is painted in the bitmap face, and I saw nothing in that road that asks for a repaint. The old check met it
only by accident. `CONTENDED` is printed once by the font fixture and is not part of its verdict. SR10470 also says that the
lock being busy was not forced, so the cause of the round 15 miss is a reading, while the QUEUE row says CLOSED.

Fix: a QUEUE row of its own. Mark the window for another paint when `with` gives up, and judge the counter.

### F36 — low, tests only — `heldhome` writes the same root and does not take the turn
`K/tests.rs:90`; `K/fs/heldwit.rs:26`, `:104-115`, `:128-166`.

`replace` puts an old root-directory sector back on purpose. `heldhome` makes and deletes users, which rewrites USERS.DAT in
that root on a FAT lane. It waits only for `pathauth` to end, so it can run beside `replace`. That is the clash SR10469 closed
for `pathauth`. Also, `pathauth` may now wait up to 180 s for its turn while `heldhome` gives up after 240 s, so a slow lane can
turn `heldhome` into a SKIP.

Fix: add `heldhome` to `DISK`. Its wait for `pathauth` must then stay outside the turn, or `pathauth` could wait on it.

## The seven questions

1. **Removable.** I found no way for a disk in the USB registry to look built in: `Default` counts as removable when it is USB
   entry 0 or has a non-zero slot (`fat.rs:2003-2006`, `:2018`), and SATA, NVMe and card sources carry no USB unit (`:2008-2011`). A
   built-in disk behind an internal USB bridge or USB card reader is skipped, by the rule. USB as the only disk: works when the
   stick is the root; otherwise F30.
2. **Crafted half row.** It cannot delete a real account or a home with files. Only the marked row goes, and only a row with no
   password can carry the mark (`users.rs:277`). The name must pass `name_ok` (`:239`), so no path can be built from it. The home
   must be recorded as that uid's and be empty (`:5767-5772`; `fat.rs:3688-3693`). Hiding an account this way needs write access
   to USERS.DAT, which already allows more. With several marked rows only the last one's home is looked at.
3. **Read-only store.** I found no write road left. Saves need a pin (`:5969`), the id stays in memory, the move recovery asks
   `native_save_ok` (`:4565`), and the second view refuses writes (`unafs.rs:268`). A home folder for a foreign account is still
   made on this system's own native volume (`:3426`); that is not the store.
4. **Reopening the first-user form.** Not when the accounts are on the root: a root in doubt is never given up
   (`seat.rs:877-880`, `:993-995`). Yes when they are on another fixed disk that has not been read this boot and errs for about
   12 s. Someone who can do that could already pull the disk before power-on and get the same form, so it gives no new power. It is
   lasting, though: once the root has a user, the other disk is not asked again (F29, step 4).
5. **fsync.** Size and first cluster are on the card before it answers 0. Other FATs write the entry through. Limits: F32, and
   other programs' mapped pages.
6. **DISK turn.** I found no deadlock: the tasks these fixtures start run their own bodies, not registered fixtures. Gap: F36.
7. **A11YTREE.** The ring check itself is sound. It did stop showing a real paint fault: F35.

## Not read, not known

- `seat_check.rs`, `seat_trace.rs` and the wall registry diffs were not read. The host model has 8 rungs and the kernel 16.
- No capture was opened. The results quoted in the LEDGER rows are the builder's.
- What a session-less desktop can reach (F30), and how often the font lock is busy on a real machine (F35).
- SR10463 and SR10465 say themselves that the card's held-back entry has no test leg and that the panic edges are
  type-checked only.
