# REVIEW 056cc8ea8 (exec-join)

Delta: `71af9c682..056cc8ea8`. Code commits ec13ff4d4 and 274584158; 056cc8ea8 is docs only.
Read by sha. Nothing was built, booted or run. Everything below is a reading. Boot results are the ledger's, not mine.
Paths are under `unaos/crates/kernel/src` unless they say otherwise.

## Verdict

**This tip may go to the remote.** I found no blocker and nothing at medium. There are four new low findings (F62-F65).
F60 stays open and queued (OPENREADBIND).

| item | state |
|---|---|
| F56 kernel names on a rename | closed, with a limit the ledger row states |
| F57 pages lost at Log Out | closed; F62 is a narrow race beside it. No run had a changed page at Log Out (LOGOUTPAGESLEG 1) |
| F58 unreadable accounts disk | closed |
| F59 clean mark against a writer | closed by reading; the busy case has not been run (LOGOUTPAGESLEG 2) |
| F60 open file read into the next session | open, OPENREADBIND |
| F61 log address after a move | closed by reading; the move has not been run (LATEROOTLEG) |
| OWNFILESNOSLOT remainder | closed by reading; no boot had the case (LOGOUTPAGESLEG 3) |

## Hunt 1: roads that make a name (F56)

- **Rename.** `fs/vfs.rs` `rename_by` refuses every principal but the kernel when the destination is `kernel_only`, on any
  volume. The shell's mv, the desktop's `hand_of`, Trash restore, undo and Linux `rename` (82) all come through it.
  `FatBackend::rename` also asks for the destination itself.
- **Create, mkdir, copy, put_file, StreamOut.** All reach `FatBackend::create`, which asks `authorize_write` with the leaf.
  Linux open with O_CREAT and mkdir (83) are on this road.
- **Linux link, symlink, renameat, renameat2, mkdirat.** I saw no arm for them in the dispatch list, so there is no road.
- **aarch64 rename.** Asks `kernel_only` on both source and destination.
- **Version restore.** `fs/unafs.rs:7870` rewrites the contents of an existing file. It makes no name.
- **Case, trailing dots and spaces, `STEM~n`.** `pathauth_core::fat_names` covers them. `lfn_units` (`fs/fat.rs:5602`)
  also refuses a long name that ends in a dot or a space.
- **Long name against short name.** UnaOS gives a long-named file a `~n` alias (`fat.rs:5706`), so it does not itself
  write short name `USERS.DAT` under a different long name. Such an entry has to come from another system. It can then be
  changed through its long name. SR10507 states this limit, and the hashed alias form.
- **Install, users, holocron, kept homes, PrtScr, selfhost extract.** These write the FAT directly with names the kernel
  builds, and do not ask `kernel_only`. I did not read the extract road in detail.

## Hunt 2: Log Out ends Linux programs (F57)

- **Can a program hold Log Out forever? No, by reading.** `end_for` (`arch/x86_64/linuxabi/mod.rs:1265`) waits at most
  2 s. `write_home` (`:1303`) then has its own 2 s for all processes together. After that each remaining process gets at
  most one more try, which may wait once for the volume lock.
- **Can it run on into the next session? Yes, if it is still there at the bound.** It stays asked to end, can make no
  child, and its later writes on the stick are refused. It can still read files it already holds open: that is F60.
- **Can another person see "File not saved"? Not on the screen, by reading.** `users::LOST` is keyed by uid and shown
  only to that uid after sign-in; Log Out clears the notice. The file names do go to the serial line and the boot log
  (`changes lost at log out: ... files=`), so whoever can read that log can read them. Older lines did the same.

### F62 (low): a program that is starting can miss Log Out

`run_inner` asks `closing_now` at `mod.rs:800` but registers its process only at `:893`, after disk reads. If
`end_for` walks the table in between, it finds nothing and returns. The program then starts after Log Out as the closed
principal, and nothing asks it to end. `closing_now` is also false once `session_over` has run, so a start that reaches
`:800` that late is not refused there either. Its home is refused to it by `principal_over`, and it can make no child.
The window is older than this delta; the new check narrows it.
**Fix:** ask `principal_ended` again right after `proc::register`, before the spawn, and leave through the normal cleanup.

## Hunt 3: the Trash road and the stack

**No product task that I found removes Trash on a 16 KiB stack.**

| road | task | stack |
|---|---|---|
| Dock's Empty Trash, drag to Trash (x86) | `usb-pump`, through `desktop_app_service` (`main.rs:6026`, `desktop_uefi.rs:709-710`) | 48 KiB |
| shell `rm`, `trash empty` | `shell-job` (`shelltask.rs:78`) | 64 KiB |
| kept homes | `kept-homes` (`heldhome.rs:1138`) | 48 KiB |
| Dock's Trash reading (no removal) | `dock-trash` | 32 KiB |

- **Depth.** `trash_core::delete_tree` (`unaos/libs/fs/trash_core/src/lib.rs:473`) is a loop, so a deep folder costs no
  stack. Quarry's own two deletes recurse, capped by `MAX_TREE_DEPTH` 6 (`video/quarry/ops.rs:23, 114, 2050`). I read
  them as running on the desktop pass and did not trace which task that is for every press.
- **Figures.** The fixture used about 15.9 KiB of 16 (520 bytes left), with its own frames on top of the product road.
  `maskedbind/frames.txt` gives `usb-pump` a deepest road of 34,768 bytes with 13,864 left, and `dock-trash` 25,112 with
  7,136 left. That file calls its figures lower bounds, and they are older than this tip. I did not add up frames myself.
- **Not read.** The aarch64 tasks' Trash roads, and the x86 `input` task, which is spawned with plain `spawn`.

### F63 (low): `fat-resolve` writes a FAT on 16 KiB and has no reading

`fs/removable.rs:299` starts the torn-move resolver with plain `spawn`. It is not in `DEEP_TASKS`, and the name appears
nowhere else under `unaos` or `docs`. It binds the FAT, runs `resolve_duplicates`, then posts a notice. It runs on a
person's machine whenever a stick arrives marked dirty. REMTRASH, also a FAT road, did not fit the same size. I have no
figure for this one, so this is a gap and not a seen overflow.
**Fix:** take a frame reading, or give it 32 KiB now.

### F64 (low): the 32 KiB for REMTRASH has not been exercised

SR10513 says the login boot at 274584158 was a SKIP with no guard hit. A SKIP does not run the legs, so it says nothing
about the new size. The two red legs (clickkey, swap) have not been run on it either. REMTRASHLOGIN is queued for this.
**Fix:** close that row only on a run with somebody signed in that prints the stack left.

## Hunt 4: the boot stick leaves /volumes

- **Removing a different stick.** Listed disks are matched by index, slot, size and attach number, so another stick is
  not taken for a listed one. The root is matched by slot and size only (`fs/removable.rs:215`). If the boot stick is
  pulled and one of the same size goes into the same slot, that stick is kept off the list. That part is older.

### F65 (low): two gaps when the boot stick leaves the list

1. **It can stay listed.** `bootdisk::survey` calls `sysdisk::root()`, which asks for a new look, at `:609`, and stores
   `CACHE` at `:610`. A `reconcile` on another core in between does its own walk. If that walk meets a busy disk it has
   no root, the stick stays listed, and nothing asks again until a disk comes or goes.
   **Fix:** store `CACHE` first, then call `root()`.
2. **It can stay marked dirty.** The `system-disk` branch (`removable.rs:236-241`) drops the mount without `flush`. If a
   write through `/volumes` had cleared the clean mark, this branch does not set it back.
   **Fix:** flush before the detach.

## Not read

The selfhost extract road in detail, aarch64 task stacks for these roads, and the host tests' results.
