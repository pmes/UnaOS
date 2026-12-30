REVIEW: PASS WITH CONDITIONS

exec-maskedbind round 4: de2a95b2d..8c1f0d616 (last code 9ba7bd3e4). Read by sha. No build, no run, nothing under /tmp or
the session scratchpad. Paths under unaos/crates/kernel/src. "aa/sys" = arch/aarch64/syscall.rs, "fbcon" = video/fbcon.rs.

The ring is sound. Prints no longer draw on the printer's stack. All five of my conditions are built. Fit to land after P1 and
R1; the rest can be queue rows.

## Conditions, worst first

P1. A kernel fault on aarch64 can now leave nothing on the glass. `aarch64_fault_handler` (arch/aarch64/exceptions.rs:695-733)
  prints "=== AARCH64 EXCEPTION" and the registers, then `hlt_loop`. On this branch it never calls `enter_panic_mode` or
  `panic_screen`. So `glass_takes()` is true and the lines go into the ring (fbcon:721). Before this round the dying core drew
  them itself. Now `glass` must draw them, from another core. If the fault is on the core `glass` lives on, that core is gone
  and the words are never drawn. (While the GUI holds the panel, neither version shows them.)
  exec-guardpage cures it: its `stop_machine` enters panic mode first. Land that first or together, or call
  `enter_panic_mode` + `panic_screen` in the handler here.

R1. A move to another directory opens a private file for a moment, or for good after a power cut.
  `move_entry` (fs/fat.rs:3832-3840) creates the new entry, publishes cluster and size, and only then sets the mark. In between
  the new name shows the whole file with no mark. A cut there leaves an unmarked entry with the contents; a failed mark write
  leaves it too, and two names on one cluster chain (deleting one frees the other's data; that part is old).
  Cure: set the mark on the new empty entry BEFORE cluster and size are published. On a failure, delete the new entry.

P2. The replay before a panic can be drawn and wiped at once. `glass_last_words` (fbcon:3964) fires on the FIRST print in panic mode.
  - This branch: `panic_screen` calls `publish_panel_owner` before its fill (fbcon:2187). With `witness` and `bootlog` or
    `tests-at-boot` that prints a line (video/mod.rs:344). The 2 KiB are drawn, the fill erases them, the replay is spent.
    That is the build with most text waiting.
  - After the merge with exec-guardpage: `stop_machine` prints `[stop] cause=` before `panic_screen`, so on aarch64 the replay
    always comes before the stop screen and is erased by it. git reports NO conflict in fbcon.rs, so nobody will be asked.
    It is also needless drawing on a dying (perhaps emergency) stack, before the words a person must see.
  Cure: in the merge, drop the replay where a stop screen is painted; the wire already has the text.

P3. `glass_draw` (fbcon:3908) loops until the ring is empty. While lines keep coming, `console_service` and
  `composite_owed` (fbcon:4003-4005) are not reached. So "within 16 ms" for a declined pass does not hold under a flood of prints.
  Ordinary desktop builds queue almost nothing (`conquiet`, `gui_held`), so this is `bootlog`/`livecon` only.
  Cure: leave the loop after a bounded number of steps.

R2. Two wrong sentences reach a person.
  - Renaming a file a program has open is refused as EAGAIN (aa/sys:28528), which `row_err` (fs/vfs.rs) turns into "The disk is
    busy. Try again." The disk is not busy. Say: "A program has this file open."
  - The `owner` verb: see below.

P4. Counting: a queued line is charged "absorbed" (reached the panel) when it is queued (fbcon:726). `glass_forget` later drops such lines
  uncounted (on detach, on `clear`, when the GUI has the panel). So the tap can say drawn for text nobody saw. Charge on drawing.

## (a) The ring
- Torn lines: none. A line is written whole under one lock with interrupts masked, or taken back (`r.head = start`).
- Half-written entry: not possible. The drawer copies under the same lock and moves the tail only after drawing.
- Lost wake: there is no wake. `glass` looks every 16 ms. Right choice: a print may come from inside the scheduler.
- Spinning on a lock `glass` holds: `glass` holds it for a 16-byte copy only, never while drawing. The spin is bounded (16,384
  tries), then the line is dropped and counted. An NMI, or a Display that prints while being formatted, costs one bounded
  spin and its line. No deadlock seen.
- Small: `[fbcon] N line(s) missed` can land in the middle of a line, since the drawer works in 16-byte steps. Cosmetic.
- `clear()` uses `try_lock`; if `glass` holds the console at that instant the clear is silently skipped.
- video/vperf.rs:371 times 'scroll lines' by printing. It now times queueing. Mark that figure void or use the replay road.

## (b) What a person must see
- Typed text is still immediate. The shell's Console and the login form draw themselves; they do not use fbcon. The "-- more (any
  key) --" prompt (selftest.rs:375) goes through the Console too. I found no key prompt that goes only through the ring.
- Before `glass` runs: the boot context draws in place; a task's lines wait. Order on the glass can differ from the wire there.
- One-core machine: never armed, old behaviour.
- `glass` starved or dead: no road but a panic. `GLASS_LIVE` never goes back to false. A machine that locks up hard loses
  its last lines, up to one nap, and on x86 the last boot milestone (fbcon:1624). "The last line on the glass is the last step" is no longer
  strictly true. On a machine with no serial cable this matters. Cheap cure: during boot, milestones from the boot context
  call `glass_sync`; or fall back to direct drawing when `glass` has not run for 1 s.

## (c) What this branch's panic path writes to the panel
- x86 with `wc`: the stop screen, then nothing. `_print` returns at `sealed()` before the ring. `glass` stops at `glass_panicking`.
  A step already under way on another core can still put up to 16 characters down; same class as a print before.
- aarch64, and x86 without `wc`: red fill, then up to 2 KiB of waiting text (it can start in mid-line), then "=== KERNEL PANIC ===",
  the message, and every later line, from any core, drawn in place.
- With exec-guardpage's rule: once its screen is up, `gui_held` answers true and `_print` returns at its first gate; the other
  cores are stopped before painting. The rule holds after the merge. Only P2 is wrong, before the screen.
- Re-entrancy: the replay disarms itself first (`swap(false)`), so a second panic does not repeat it. `try_lock` everywhere. A
  compositor pass is refused in panic mode (video/mod.rs:875).
- Lock held by the dead task: if the panic is inside the drawing under FBCON, `panic_screen` cannot paint here. Old weakness;
  now all drawing is in one task, so it is that task's crash. exec-guardpage paints without the lock.

## (d) A pass declined on a small stack
- The contract is the folded pass's: nothing cleared, damage stays, somebody else paints. Callers already had to live with that.
- render 96, input/usb-pump 64 KiB: a pass runs in place. EL0 at 48 KiB: in place if the syscall used under about 15 KiB.
- 16 and 32 KiB tasks (close-owed, veil-rebuild, status-tick, jd2-*) now ALWAYS decline. They only need it soon.
- Dialogs and login: the callers I read (video/desktopbuild.rs:69, lock.rs, shotsel.rs) run from render or input, or ask again
  within a limit. `shot` (shotmask.rs:315, :401) runs from the shell on render: in place, unless the shell is more than 64 KiB deep.
- I read about a dozen of the hundred callers. I found none that breaks.

## (e) The stack tables
- The method follows direct calls only. Every file road goes through `dyn VfsBackend`, so the figures of tasks that touch files are LOWER
  bounds. Most at risk on the Pi: `prefs-apply` (10,624 left, floor 6,144: 4.4 KiB of slack for all it does not see), then
  `stormfatw` and `jobs-scan`.
- Most at risk of all, by my judgement: `jd2-console` on the Orin (main.rs:2540): the default 16 KiB without `deskcascade`, 32 with
  it, and it pumps USB and the shell. No figure exists. Its pass is now declined, which helps. Read it before the next Orin flight.
- video/renderwedge.rs:290 is x86 only, 64 KiB, fixtures. Harmless. `veil-rebuild` at 32 KiB with no figure: queue it.
- X86STACKPAPER: yes, daily roads. `xhci-poll` (every key and mouse move on USB), `dock-launch` (opening a program), `net-tick`,
  `winmem-flush`, `jobs-scan`, `jobs-read`. Two more are barely inside: `login-submit` 32 B left, `prtscr-capture` 144 B. The
  runs show 5.8 KB or more left, so the deep branches were not taken. But a guard page stop is a dead machine for the person. It
  is old and not this branch's. Raise these eight now; it costs under 0.5 MB.

## (f) SHARD-PRESS (video/crystal.rs:1234)
Waiting for a folded pass is right. But the fixture does not print how long it waited, so a slowdown from 5 to 240 ms stays PASS. A person feels
about 100 ms. Print `ms=` and fail above 100 (the emulator can have its own limit). The new holder a press can meet is `glass` drawing
the console, so this is exactly the latency to watch.

## The five earlier conditions
1. Lock-out: MET. RAM is a cache of 64; full and busy answer EAGAIN, absent or failing EIO, lost is EACCES for ordinary accounts and open
   for an administrator (aa/sys:28285-28325). With the volume gone, `owner <file> none` still works (`acl_rc`, :17925).
2. Mark and row travel: MET for long rename, move, truncate, Trash; except R1. Truncate does not ask whether a program has the file
   open, though rename does: the handle keeps the freed clusters. Old, same one-line guard would do. `put_file` still deletes and creates (their
   row FATOTRUNCDELETE).
3. Busy word: MET, "busy". Two constants will meet in the merge; keep one. 24 conflicts with exec-readside, so it is a merge by hand.
4. prefs.rs unchanged, take readside's: ACCEPTABLE. It avoids two hold mechanisms. The row MASKEDBINDMERGE names what to look for.
5. Sweep: MET. Three signs are needed before it touches a file, so a person's `~BW` file is safe. Add one check: compare the row's first
   cluster with the file's, as `rowless` does. A stale row of an earlier file in that slot could otherwise name the wrong target.
ROWKEEP covers all of it in one Pi run (0x7ff). Not run: an administrator opening a lost file, and the verb itself.

## The `owner` verb's sentences (aa/sys:28429-28505)
Mostly plain and true. Fix:
- "owned by X" prints the stored key (`user:ann#1001`, or a program's hash). Show the name, or "a program".
- "owned by ann until this machine restarts; the disk is busy": not always busy, and it hides that the file will then be CLOSED to
  her. Say: "ann owns it now, but this could not be saved. Run the command again, or the file closes at the next restart."
- With no UnaFS volume it says "owned by ann" and takes the mark off: after a restart every account can open it. Say so.
- Giving a new owner drops all existing grants without a word.
- If the 16 owed places are full, `owe_row` keeps nothing and the verb says "owned by" for a row never stored. Rare.
- A row naming an owner the system does not know shows "owned by ..." though the file is closed.
- On x86: "the volume keeps each file's owner with the file" is not true of a FAT boot volume, which has no owners.

## Not read
Most callers of `composite`; the font code under a panic; Orin paths beyond the spawns; full conflict bodies.
