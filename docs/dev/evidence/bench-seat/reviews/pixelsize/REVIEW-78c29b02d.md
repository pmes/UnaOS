# REVIEW of exec-pixelsize at 78c29b02d (round 5)

Delta read: c6291cf98..78c29b02d. Branch: 48f9cd707..78c29b02d. Everything here is by reading, by SHA. I ran no
build, no test and no gate. K = unaos/crates/kernel/src, PC = unaos/libs/media/pixel_core/src.

## Verdict

- May 78c29b02d be pushed: **yes**.
- May it be merged into the tree that boots on a real MacBook Pro: **yes, by reading**. P42 is a fault a person can
  see (a card that stays on "Reading the picture..."); it should be cured soon.
- May it be merged into the tree that boots on a real Pi 4 (48 MiB heap): **yes, by reading**. The Pi 4 image line sets
  UNAOS_QUARRY and not UNAOS_FACET, so the viewer is not in that image. What reaches it is mostly fs/fat.rs, which now
  refuses where it could stop the machine before.
- Not run on metal by anyone in this round. Nor on aarch64 QEMU. Nor with large pictures at 1 or 2 processors.
- The five other branches conflict with this one (list below). The joined tree is not covered by this verdict.

## Old findings

**P33 (surface freed while in use): closed.** facet.rs `close_begin`/`close_end` 1209-1230 take the window and its
surface together under SURF, close the row, then free only that surface. `seat` moves an old surface to LEAVING, so its
address is not reused while a row may name it. `mint_row` (from 1368) refuses unless `len == vw*vh`, which closes the
address-4 fault. Orders gone through:
- viewer closed during a decode, during a frame, by Log Out, by the row's close button: freed by pointer, after the row;
- a pass still reading the row: SURFHOLD holds the block, under wm's TABLE, before the row is emptied;
- same file in viewer and Quick Look: Quick Look draws from its own buffers, nothing is shared;
- a new picture over an old one, and a message over a picture: the old surface goes through LEAVING;
- wallpaper replaced: the old picture is retired first, and `install` never pauses;
- two viewer windows: there is one window by design.
Lock order VIEW, SURF, LEAVING, SHOWN, ANIM (try_lock) against ANIM, VIEW in `tick`: no deadlock found.
Left: a hook given surface 0 leaves the old one in LEAVING (a leak, not a fault), and P43.

**P36 (one processor held): closed on x86.** wallpaper.rs `place` 401-436, `breathe` 445; x86 sched.rs `aside`,
about 10712-10828.
- 4 or more processors: a worker core. 3: the boot core once it dispatches. 2: the second one. 1: `aside`, in slices.
- A slice is 4 ms, plus up to about 1 ms of work, plus one read of up to 256 KiB.
- Not cut in slices: the colour profile pass, `veil_gen`, the generated wallpaper (the evidence shows 245 ms once at
  one processor).
- At the pauses I read, the job holds no kernel lock. The stop flag is asked at each pause.
- A 24-megapixel picture on one processor was not run. My estimate: the usual pass plus about 5 ms, more on a slow read.

**aarch64 refusal: acceptable for now, not needed before the merge.** aarch64 sched.rs:12275 `worker_cpu_apart` wants an
online secondary that is not render, input or pump. By a comment in the tree the Pi 4 gives c2 and the Orin c1, so the
refusal needs two or fewer secondaries. The reason (QUEUE PIXELSIZE-REST 15) is that the sliced road leans on the x86
boot loop. Side effect: with no core, the default wallpaper probe waits for ever and the backdrop stays flat (LOW).
The sentence is not plain. Proposed: "Cannot show <name>" / "This computer has no processor to spare for pictures just now."

**P34: closed.** PC/source.rs `turn` (backward windows are charged and limited); PC/tiff.rs `go_on` per row.
**P35: closed by the rule** in PC/budget.rs `Heap::now`. Its aarch64 case was not run.
**P37: closed.** quicklook.rs:567-584. It brings P41 and P42.
**P38: closed.** facet.rs:844 charges each chunk read; about 343,000 reads at most.
**P39: closed on the FAT road.** fat.rs:2879, 2941, 2993 (`read_file`, `read_at`, `collect_chain`). `read_span`
3116-3162 stays in the room reserved. A good read returns the same bytes. The error reaches callers as an ordinary read
error: vfs.rs:1607-1622 maps it, wmcap.rs:649-650 says "memory" and tries again. In a grep of the one-line
`read_file`/`read_at` calls I saw them handled by `is_err`, `is_ok`, `ok()?` or a match, and none unwrapped; one
fixture ignores the result (aarch64/syscall.rs:25513). fat.rs:4059 (`grow_dir_chain`) passes the error up before it
claims a cluster; fat.rs:4635 matches on it. I did not read every caller's body. The unafs read already reserved
fallibly (unafs/src/fs.rs:4265-4268).
**P40: closed, with one thing left.** A probe no longer takes the place of a chosen wallpaper (wallpaper.rs:269), the
sign is tied to its window's id, the TIFF reason is kept, the sentences are plain. On aarch64 all roads share one core
(QUEUE says so).

## New findings

**P41 LOW today, a deadlock if a second task ever serves Quarry. quicklook.rs:568-580 against 375-381, 458-461, 548-553.**
`make_or_stop` holds PICS while it locks PREV, WANT and PANEL, and holds `want` while it locks PANEL and PICS. `show`
and `rerender` hold PANEL and then take PICS and `want`. Case: task A in `show`, task B in `make_or_stop`, on two cores:
both spin for good. By reading this is not reachable now: on the x86 split-core path the calls I found are in
`x86_render_service` (main.rs:6831, 6936); on the Orin both callers (`jd2_console_pump`, `orin_render_service`) are
cooperative tasks pinned to cpu 0, and I saw no yield with these locks held; the Pi 4 image has no viewer. Cure: clone
`now` out in its own `let`, and compute `looked_at` before `ask`. Do it before Facet is armed on the Pi 4.

**P42 LOW-MEDIUM. millercols.rs:256-281, quicklook.rs:567-584.** The columns card can stay at "Reading the picture...".
Case: Columns view, select a slow picture, change to another view before it lands (the decode is stopped), change back.
PREV still matches path and size, so nothing asks again until another picture lands or the selection changes. Cure:
clear PREV, or move PICS_LANDED, when a job is stopped.

**P43 LOW. facet.rs:1141-1175.** `still_waiting` can put up its message while another pass starts the job. Needs an
aarch64 machine with Facet, no spare core, and two tasks in `facet::service` at once. Two rows may be made and WIN
written over: one row is orphaned, or a surface is freed under a row still up. Not reachable on a MacBook Pro by
reading: a core is always given, so the wait never reaches 300 ms.

**P44 LOW. docs/dev/evidence/pixelsize/qemu-round5.txt.** The file says its 4-processor run "was built before a sign's
close was tied to its window's id". So that run is not of this exact tip. Its lanes are red at every count: 83 of 102
witnesses at 4 processors, 62 at 2, none counted at 1. I did not compare each red with the base.

**P45 LOW. x86 sched.rs `aside`.** Its stack has no guard page. The mark is checked by `assert!` after the turn, so an
overrun has already written over the heap, and then the machine stops. One processor only.

**P46 LOW, older than this branch. x86 sched.rs:10018-10019 `spawn_slab`.** A task's stack is an infallible `vec!`. A
picture job started on a worker core with the heap nearly full stops the machine instead of being refused; `aside`
(10750) uses `try_reserve_exact`. Case: heap with under about 64 KiB in one piece, press space on a picture.

**P47 LOW. PC/../tests/shipped_pictures.rs:188-199.** The test compares only names present in both lists and asks for more
than 200. A picture that vanished from the 409 kept lines would not turn it red. Cure: ask for every kept name.

## The kernel as a whole

- `unsafe`: two new blocks in the kernel (`switch_context` and `cld`, both in `aside`), each with a SAFETY comment. The
  one in `fits_panel` was in the base too; the review of c6291cf98 called it new, and that was wrong.
- New ways to panic: the `assert!` and `unreachable!` in `aside`. No new unwrap or expect in the added lines (grep).
- Locks: only P41 found.

## Budget: owed for the move to budget_core (frozen at ee738cd63)

Counts are lines matched by grep, not compiled:
- pixel_core/src outside budget.rs: about 280 lines, 3 of them in scaled_tests.rs.
- Callers outside tests: about 40 lines, 18 of them in the kernel (facet 10, facet_raw 4, wallpaper 2, facet_anim 1,
  appres 1).
- One call of vp8_core (webp.rs `planes`), and its RATIO, which nobody has measured.
The mapping is in QUEUE.md:631. Most of its target names I found in budget_core at that SHA (`Meter`, `left_bytes`,
`back_to`, `give_back`, `prepay`, `hold_more`, `let_go`, `on_live`, `with_live`, `with_stop`, `with_output`). I read
signatures, not behaviour.

## Merge conflicts (`git merge-tree`, base 48f9cd707 for all)

- exec-codecsize 90e728f4a: docs/dev/LEDGER.md, handlers/facet/src/source.rs, K/video/facet.rs
- exec-fontsize a0e53bda7: docs/dev/LEDGER.md, unaos/crates/user-aether/src/main.rs
- exec-docsize 8614f0f89: docs/dev/LEDGER.md
- exec-demuxsize eb5fe3ca9: docs/dev/LEDGER.md
- exec-join 281b69eda: docs/dev/LEDGER.md, K/video/facet.rs, K/video/wmcap.rs, unaos/scripts/kernelwall.registry

Take care in facet.rs:
- **exec-codecsize**: keep this branch's `show_message` (it ends in `seat(surf)` and `mint(.., era)`). The other side
  writes `*SURF.lock() = surf` and would bring P33 back. Carry over only its wording (`e.say()`).
- **exec-join, `close`**: keep `close_begin`/`close_end` and add its `LISTED.lock().take()`.
- **exec-join, `Cmd::Next/Prev/Delete`**: keep this branch's empty arm. The other side's `callout::post` for a card
  with no Trash must replace `video::notify` at facet.rs:1775, where this branch now does the delete (outside the hunk).
- **exec-join, wmcap.rs**: one large hunk; it moves the program's life cycle out (deskprog.rs). This branch's change to
  the read error ("memory", tried again) must be carried there: deskprog.rs:474 maps every read error to "unreadable".
- **exec-join, registry**: ceilings must be counted again on the joined tree, not picked from one side.

## Guarded files, registry, digests

- player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs: `git diff --stat` printed nothing.
- Registry: 14 lines added, 13 removed. Raised: fat.rs, facet.rs, appres.rs, facet_raw.rs, wallpaper.rs, facet_anim.rs,
  quicklook.rs, attrcols.rs, millercols.rs, crate pixel_core (199302 to 332914, tests counted). New: crate raw_core.
  Lowered: shell.rs, settings.rs. Each raise has a reason that fits the code I read. The gate was not run by me.
- Digests: pictures-before.txt has 409 lines. The test compares by name (see P47). I did not run it.

## Not read

svg_core, vp8_core, raw_core; most of wm.rs, main.rs and both schedulers; `surfhold` in allocator.rs (callers and
comments only); facet_raw.rs and appres.rs except in part; the webp, gif, jpeg and png decoders in this pass; tiff.rs
and reduce.rs except in part; test bodies other than the end of shipped_pictures.rs; most of the evidence files;
budget_core beyond its signatures; the other five branches beyond their conflict hunks.
