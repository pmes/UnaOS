# MEASURE-R3: GLASSAUTH round 3 (DESIGN-R3.md), read at d4f299e9a

MEASURE: PASS, with the 12 numbered conditions at the end. Conditions 1 to 4 are defects the design text would
build if followed literally; each is a few lines. Read by sha only. No build, no QEMU, nothing run.
Paths are `unaos/crates/kernel/src/<path>` unless they start with `unaos/`.

## A. The 15 conditions of round 2

| # | subject | in R3 |
|---|---|---|
| 1 | seat decision not in RULINGS.md | in (§4, C9) |
| 2 | two constructors | in (§1.2) |
| 3 | fail-closed per-line mark | in (§4); one leak on abort, condition 8 |
| 4 | glass-console lines never tagged | in (§4) |
| 5 | screen-not-built arm | in (§1.3) |
| 6 | effect sentence | in (§4) |
| 7 | handles cross tasks as handles | in (§1.6), but the export's vplay job is missed (condition 5) and `Actor` is not `Send` (condition 6) |
| 8 | commit 1 standalone | in (§8) |
| 9 | O5 cut | in |
| 10 | content is one resolution | in for versions; S13 went wrong (condition 7) |
| 11 | logout ends the jobs, no exemption | in (§7); conditions 1 to 4 |
| 12 | gate tokens | in (§6); one blind spot, condition 9 |
| 13 | count column | in |
| 14 | gate residuals in the header | in |
| 15 | `wire-job-mix`, `wire-untracked` | in (§10); "no task id" is held by host tests, accepted |

## B. (i) The `export::start` wrapper

- Outside `export.rs`, the only callers are `video/player.rs:1537`, `:1592`, `:1716`, `:1875`, `:2051`, all in fixtures.
- The one live road is `export::shell_verb`, dispatched at `shell.rs:5992`. It calls a **bare** `start(&edl, &out, o)` at
  `video/export.rs:342`. The token `\bexport::start\s*\(` cannot see that. If C6 forgets that line, a person's
  `nle export` runs as the kernel and the gate stays green. So: yes, a glass road can still reach the wrapper.
- K12 is on the allow-list by intent, but the design gives no entries or counts for the five calls (condition 9).
- `export::start` calls `super::vplay::start(edl)` (`export.rs:153`). The job then reads the EDL and reels on its own task
  (`vplay.rs:1044`, `:1049`, `:1055`). With V37's "`start` takes or makes the handle", a kernel export (wire line, or
  player.rs's fixtures) reads as the person or is refused, and output and input carry different principals (condition 5).

## C. (ii) The Print Screen abandon path

The shape is right: `JOB` is taken once per slice and put back (`prtscr.rs:545`-`:552`), and a slice is short
(`:519`), so the wait is short. Four gaps:

1. **The FAT arm can write to LBA 0.** There are three write roads, not two. The job first tries
   `mt.create(vpath)` on any root; if that works, `routed` is set (`:1393`-`:1398`), on a FAT root too. Only the raw
   fallback sets `dir_lba`/`dir_off` (`:1404`-`:1408`). On a routed FAT capture they stay 0, and `first` stays 0
   (`:1352`). `delete_located(0, 0, 0)` has no chain to refuse on (a zero-length file owns none, `fs/fat.rs:4013`), then
   `mark_dir_deleted(0, 0)` reads sector 0, edits it as a directory entry and writes it back (`fs/fat.rs:3993`-`:4003`).
   That is the volume's boot sector or the disk's MBR. The branch must be on `routed`, not on "native or FAT".
2. **Synchronous captures are missed.** `capture()` (`:1054`; callers `shell.rs:5580`, `shotsel.rs:467`) and
   `capture_named` (`:2409`; `shotmask.rs:486`) hold the job on the stack with `IN_FLIGHT` set and `SLICING` clear.
   The design's loop reads that as "nothing to end". The slice then meets the generation check, the file stays
   truncated and nobody is told.
3. **A start race can jam Print Screen until reboot.** `service_owed` stores `JOB` and only then sets `SLICING`
   (`:581`-`:582`). If logout takes `JOB` between the two and calls `finish`, the late store leaves `SLICING` true with
   `JOB` empty, and every later pass returns at `:549`.
4. Between `begin` and the first piece no file exists (`created` false, `:1380`), so "the unfinished file was removed"
   would be untrue.

## D. (iii) The 2000 ms wait (U6)

**The bound on the wait holds. The claim that it covers one export frame at the largest accepted size does not.**

- Largest accepted: the encoder takes even sizes up to 16384x16384 (`unaos/libs/media/h264enc_core/src/lib.rs:510`), and
  `export.rs` adds no cap (`Exp::sized`, `:750`). That is 1,048,576 macroblocks against 8,160 for 1080p: 128 times.
- The source says a 1080p picture is "far past" 50 ms (`export.rs:38`-`:40`). At only 50 ms, 128 times that is 6.4 s.
- One `frame` call is not one picture. With `--bframes 4` an anchor codes up to five (`lib.rs:654`-`:717`), and scene-cut
  windows go through the same call (`:665`). `finish` adds the encoder flush, the AAC tail and the moov
  (`export.rs:265`-`:282`), all while `ENC` is empty.
- I found no measured kernel milliseconds per frame in the ledgers or docs. 1080p without B frames probably fits; 4K with B
  frames is about 20 times 1080p's single picture, over 1 s even at 50 ms, and may not fit. Both are estimates.
- When it does not fit, §5 says "An export was stopped when you logged out; the unfinished file was kept." That is
  the right sentence. After the generation moves, each write and the unlink are refused, so nothing more reaches the
  disk. **Keep 2000 ms**; a longer wait costs every logout. `bg_kill` already yields up to 2000 ms inside a logout
  (`arch/x86_64/syscall.rs:16777`, `:17174`-`:17180`), so this kind of wait is not new there.

Three defects in the export half:

1. **The next user's video plays silent.** If logout takes the `Exp`, the worker's `finish` returns at `export.rs:221`,
   before `bus::take(jid)` at `:222`. The capture `CAP` stays armed, and `bus::open_fmt` sends every vplay sound to any
   armed capture without asking whose it is (`:418`-`:421`). Sound stays lost until another export runs to its end.
2. **A stopped export can go unreported.** With `STOP` set, the worker may put the `Exp` back and then take it again in
   `frame` or `finish` and abandon it itself. Logout then finds `ENC` empty and `BUSY` clear, and says nothing.
3. Logout ends whatever is in `ENC`, including a kernel export from the headless wire, and would tell the person about it.
   `begun` false (`:303`-`:308`) has the same untrue "removed" sentence as C.4.

## E. Other findings

- **S13 regressed from round 2.** `snap ls` / `snap cat` read a snapshot by generation (`shell.rs:7760`-`:7779`, `:7825`).
  R3 maps them to `a.versions` / `a.read_version`, which are per-file versions, a different feature.
- **`Actor` is not `Send`.** `MountTable` holds `Box<dyn VfsBackend>` (`fs/vfs.rs:525`-`:538`) and the trait has no `Send`
  bound (`:167`). `static ENC` and `static JOB` need it. `prtscr.rs:1136`-`:1139` already carries `unsafe impl Send` for this
  reason, and its stated reason (used only while the `JOB` lock is held) does not match `:545`-`:552`.
- **An aborted wire job leaves the mark set.** Ctrl-C retires the task from the scheduler, which drops the `Task` and never
  returns to its frames (`arch/x86_64/sched.rs:6586`-`:6625`), so the guard's Drop does not run. Ids come from a counter
  that only goes up (`:1900`, `:2437`), so no other task becomes the wire. But the slot stays taken, and every later
  wire line acts as the person until reboot.

## F. Size

Right-sized. CUT nothing further. Condition 3 removes the need for `STOP` to be cleared by `start_as`.

## G. Not checked

Nothing was compiled or run. Not read: whether the toast store at `login.rs:759` renders at that moment, aarch64's kill path,
the exact fn names around player.rs's five calls (`--seed` prints them), and real encode time on any board.

## CONDITIONS

1. **Print Screen delete branches on what the job did.** One `Job::abandon()`: `created` false: no file, touch nothing.
   `routed` is `Some`: `a.unlink(vpath)`, on native and FAT roots alike. `routed` is `None` and `created`:
   `delete_located(dir_lba, dir_off, first)`, and only if `dir_lba != 0`. Never call it for a routed job. If a routed
   unlink on a FAT root is refused to the person, the verdict is Kept.
2. **Print Screen end covers every holder.** `prtscr::end_for_logout` sets the ending mark, takes `JOB` only when `SLICING`
   is set, and otherwise yields while `SLICING` **or** `IN_FLIGHT` is set. `Job::slice` checks the ending mark and the
   generation first; on either it calls `abandon()` itself and returns `LoggedOut`. This covers `capture()`,
   `capture_named` and a slice in progress. In `service_owed`, set `SLICING` before storing `JOB`.
3. **The ending mark is a generation, and only a person's job is ended.** Both `end_for_logout`s store the closing session's
   generation; a job is ending when its handle is a person handle of that generation. Nothing has to clear it. A kernel
   handle's job is left running and makes no toast. §1.5's generation refusal is likewise for person handles only.
4. **Export end: clear the sound capture and record the outcome.** In `export::finish` call `bus::take(jid)` before the
   `ENC` check at `:221`; it is already filtered by `jid`. Whoever abandons (logout, `frame` or `finish`) records NoFile,
   Removed or Kept in one place; logout reads it once `ENC` is empty and `BUSY` is clear. An export that finishes
   within the wait is complete and makes no toast.
5. **One handle for the whole export.** Add `vplay::start_as(&Actor, path)`; the job's EDL, reel and stat reads use that
   handle. `export::start_as` passes its own. `vplay::start(path)` keeps its signature and means `person()`, for
   guarded `player.rs`. `export::write_file` takes the handle its caller holds.
6. **`Actor` crosses tasks by a stated rule.** `unsafe impl Send for Actor` (never `Sync`) with the reason: one owner at a
   time, moved between tasks and never shared. Fold `RoutedMt` into it and drop its inaccurate comment.
7. **S13 as in round 2.** `snapls` passes `a.who()` to `read_authz` (`shell.rs:7779`); `snapcat` calls
   `unafs::snapshot_read(gen, path, a.who())` (`:7825`). Both keep their one hold. The `snapshot_read` hit gets an
   allow-list entry.
8. **Clear the mark on abort.** `shelltask::abort_poll` does `WIRE_TID.compare_exchange(dead_tid, NONE)` when the job was
   reaped. If it was abandoned instead, leave the mark alone.
9. **Close the wrapper's bare road.** `export::shell_verb` calls `start_as(&Actor::for_line()?, ..)`. Add a gate token for a
   bare `start(` scoped to `video/export.rs`, with no allowed hit but the definition. The allow-list holds one
   `export::start` entry per player.rs fn, with counts that sum to five.
10. **Toast words match the outcome.** Add the NoFile pair: "An export was stopped when you logged out." and "A screenshot
    was stopped when you logged out." Use "removed" only after an unlink that succeeded.
11. **U6 is answered, and said.** Keep 2000 ms in total. SECURITY.md and R15 say that a large export frame (4K with B
    frames, or bigger) can outlast it and its partial file is then kept. C9 prints the wait used and the frame size.
12. **Legs for the above** in `tests glassauth`: (a) after `ended-export`, a second login plays a clip and its sound reaches
    the live mixer; (b) a routed capture ended on a FAT root leaves sector 0 byte-identical; (c) `screenshot` run
    synchronously and ended by a logout leaves no file; (d) after an aborted wire job, the next wire line is `kernel`.
    Any leg the bench cannot stage prints `skip(<reason>)`, never a pass.
