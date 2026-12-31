# advmem2, second read: the victim rule, and the cures of the first report

Tree: `e71e83582`, merged unchanged into my branch. Paths as in REPORT.md. **RUN** = a host test over their files or their rule code did it.
**READ** = by reading. **PAPER** = my own model or arithmetic only. Nothing was booted.
Files here: `cases-mine.txt` (my cases, committed as `b382fa176` before any rule ran on them), `model.py` (the rules written from the text of
VICTIM-RULE.md, not from `victim.rs`), `table2-tests.rs.txt` (my cases through their rule code), `adv-tests-2.rs.txt` (tests b01 to b08),
and the outputs.

## Verdict on the pick: build (d) with named changes. Not as it stands.

(d) is the best of the four, but not by what the table says. On their 28 cases it is wrong once. On my 22 it is wrong **8 times**, level
with (b). "1 of 28" says how well it was fitted, not how it will do.

| wrong cells | (a) | (b) | (c) | (d) | (e) = (d) with change 1 |
|---|---|---|---|---|---|
| their 28 | 8 | 6 | 5 | **1** | 0 |
| my 22 | 10 | **8** | 11 | **8** | 7 |
| all 50 | 18 | 14 | 16 | **9** | 7 |
| programs a person would keep that were ended, all 50 | 24 | 31 | 33 | 24 | 19 |

The last line matters: (d) is wrong half as often as (a) but ends as many innocent programs, because when it is wrong it takes a whole branch.

**Change 1: spare the top of the branch, once.** When (d) stops at a program whose children are each too small, it ends the children AND the
program that started them. That is right for `make` and wrong for an editor. My case 11: an editor of 100 whose helpers hold 127, 120, 60
and 5. (d) ends the editor, with whatever was not saved. With the first helper at 128 instead of 127 it ends only that helper. So one
megabyte decides whether the person loses their work. Rule (e): if what hangs under the top gives 128 MB and at least what the top holds,
end that and leave the top. `make` then fails by itself. It repairs case 11 and their own wrong cell, and in 14 and 22 the notebook server
and the shell live. "Once": a launcher that was spared can start its swarm again, so the next time soon after, it ends too.
I made (e) after seeing the cells, so its 7 is no more a blind number than their 1.

**Change 2: a fork that has started a program is a node of the tree.** Units forget it. Case 03: `( for ...; do job & done )` beside a server
of 400. The loop is a copy of the shell, so its jobs hang under the shell directly, and the server is ended for 540 MB of jobs. (b) gets it
right. PAPER: with this change 03 is right and no other of the 49 cells I modelled changes; all 50 then have 6 wrong.

**Change 3: do not ask again until 128 MB are back.** Ask again when a program still lacks a page. In their two "just under F" rows an editor
of 100 dies because the hog gave 127. The loosened "wrong" hides that: read strictly, (d) has 3 wrong of 28, not 1. The kernel does ask
only on the next refused page (`oom.rs`), so this is about what gets built.

**Change 4: books that can be read without the process's lock are part of the rule, not a later speed-up.** See a03 below.

**What no version of it knows** (all four rules wrong, or all but one): a child a little smaller than its parent (13, 20: python with a day's data
dies with its solver); a leaking worker a little smaller than what its server loaded before it forked (07); a swarm whose starter has
exited, beside a build (17). This should stand in the text a person can find, beside the one wrong cell it names now.

**The table itself.** It reproduces here cell for cell. My model, written from the words, gives the same pick in the 27 cases I modelled (not
"ended, not swept") and in all 110 cells of mine, so the text and the code say the same rule. What they changed when they loosened "wrong"
is told honestly and is right for the kernel, but see change 3. Of the three cases added, one is (d)'s only wrong cell: that is fair play.
What the table lacked is a program worth keeping in the MIDDLE of the tree: every parent in it is a launcher or a hog, but for one editor
of 300 with a server of 800, far from the edge.

**Time.** 93 ms is not the obstacle: the kernel already walks every program's pages at this moment, with rests. The obstacles are the lock
(change 4), a list with an entry per frame, 10 bytes each, which the kernel cannot allocate when memory is out, and the file pages mapped
by one unit, which they call open themselves.

## a06 and the three others

**There is one a06 in the tree, mine, unchanged.** I found no second version beside it, no ignore mark, and nothing in the suite that states a
new outcome. If one was meant to be there, it is not in `e71e83582`. So I rule on the outcome.

*What a06 asserts:* cargo of 40 is not the first to end beside twelve programs of 34. *What it does not say:* who started the twelve. The rule
hangs on exactly that, and my test is at fault: all `new()` programs hang under process 1, and in a06 process 1 is cargo. RUN, with (d):

| shape | who ends under (d) | right for a person? |
|---|---|---|
| a06 as I wrote it: cargo is the typed program, the twelve are its children | all thirteen: the run is over | no |
| the twelve come from one program | the twelve and their starter; cargo lives | **yes** |
| all thirteen typed in one shell | cargo, then three jobs | acceptable, not good |

**Ruling.** Restate a06 with the twelve under one starter and a shell as process 1, and keep `!asked(cargo)`: that is what I meant, and (d)
meets it. For the third shape, their table lets cargo go ("may: job, cargo"). I accept it: thirteen programs a person started one by one
are nobody's swarm, and ending the largest is a rule a person can understand. But it is a new promise and must be written as one, a
second test, not as a06 passing. The first shape stays a true failure of (d), and of (a). Change 1 repairs it.

**a03, a05, a11 also stay red under (d) as written** (RUN), because the hog is process 1 in all three and (d) then ends everything, cargo too. "They
wait for the rule" is not true of the tests as they are. My fault again. Put a shell first and change nothing else:
- **a05:** right under (d) (the family ends, cargo lives). The assertion stands.
- **a11:** right under (d). The assertion stands.
- **a03:** right by the rule, but the rule cannot see it. a03 is about a hog whose lock is held; a walk needs that lock. Only books kept as pages
  come and go cure it. If (d) is built with a walk, a03 must stay red, and it should not be changed to go green.

## My cases

(a) to (d) are their functions, (e) is change 1. The number is the MB that came back; "2x" = asked twice. RUN. My model gives the same picks.

| case, MB (who a person would let go) | (a) | (b) | (c) | (d) | (e) |
|---|---|---|---|---|---|
| 01 a build of 111 programs, 3 at once, one of 3,050 (big) | big: 3061 | big: 3061 | big: 3061 | big: 3061 | big: 3061 |
| 02 a linker of 1,200 under one of three rustc (ld) | ld: 1204 | ld: 1204 | ld: 1204 | ld: 1204 | ld: 1204 |
| 03 a server of 400, and a loop in ( ) that started six jobs of 90 (job, loop) | **WRONG** server: 401 | loop, 6 job: 542 | **WRONG** server: 401 | **WRONG** server: 401 | **WRONG** server: 401 |
| 04 a database of 900 that has run all day, a build of twelve cc of 100 (cc, make) | **WRONG** db: 903 | make, 12 cc: 1209 | **WRONG** db: 903 | make, 12 cc: 1209 | 12 cc: 1204 |
| 05 a browser, its zygote, five tabs, one of 700 (bad) | bad: 702 | bad: 702 | **WRONG** zygote, 4 tab, bad: 1084 | bad: 702 | bad: 702 |
| 06 a web server of 400 loaded before it forked, six workers of 10, one leaks 600 (leak) | leak: 603 | leak: 603 | **WRONG** web, 5 w, leak: 1058 | leak: 603 | leak: 603 |
| 07 the same, the leak is at 380 (leak) | leak: 382 | **WRONG** web, 5 w, leak: 838 | **WRONG** web, 5 w, leak: 838 | **WRONG** web, 5 w, leak: 838 | **WRONG** web, 5 w, leak: 838 |
| 08 a database: 600 of shared memory, ten backends of 20, an editor of 200 (pg) | **WRONG** editor: 200 | 11 pg: 855 | 11 pg: 855 | 11 pg: 855 | 11 pg: 855 |
| 09 a server of 500 whose starter has exited, a build of five rustc of 200 (rustc, cargo) | **WRONG** server: 501 | rustc: 200 | **WRONG** server: 501 | rustc: 200 | rustc: 200 |
| 10 three windows of a terminal server: an editor of 150, six cc of 110, a database of 300 (cc, make) | **WRONG** db: 301 | make, 6 cc: 667 | **WRONG** db: 301 | make, 6 cc: 667 | 6 cc: 662 |
| 11 an editor of 100 with its helpers: 127, 120, 60, 5 (just under F) (lsp, ts, lint, git) | lsp; then ts: 247, 2x | **WRONG** editor, lsp, ts, lint, git: 413 | lsp; then ts: 247, 2x | **WRONG** editor, lsp, ts, lint, git: 413 | lsp, ts, lint, git: 313 |
| 12 the same, the first helper holds 130 (just over F) (lsp, ts, lint, git) | lsp: 130 | lsp: 130 | lsp: 130 | lsp: 130 | lsp: 130 |
| 13 an editor of 600 and its language server of 550 (lsp) | **WRONG** editor: 602 | **WRONG** editor, lsp: 1154 | **WRONG** editor: 602 | **WRONG** editor, lsp: 1154 | **WRONG** editor, lsp: 1154 |
| 14 the typed program is a notebook server of 140 (over F) with three notebooks: 139, 60, 40 (train) | **WRONG** notebook: 140 | **WRONG** notebook, train, notes, draft: 380 | **WRONG** notebook: 140 | **WRONG** notebook, train, notes, draft: 380 | **WRONG** train, notes, draft: 239 |
| 15 the same, the server holds 120 (under F) (train) | train: 139 | train: 139 | train: 139 | train: 139 | train: 139 |
| 16 make itself is what was typed: twelve cc of 110 (cc) | cc: 220, 2x | **WRONG** make, 12 cc: 1328 | cc: 220, 2x | cc: 220, 2x | cc: 220, 2x |
| 17 ten programs of 100 whose starter has exited, a build of three rustc of 110 (bee) | **WRONG** rustc: 220, 2x | **WRONG** cargo, 3 rustc: 391 | **WRONG** rustc: 220, 2x | **WRONG** cargo, 3 rustc: 391 | **WRONG** 3 rustc: 331 |
| 18 four services under one starter: 300, 200, 60 and a leak of 320 (leak) | leak: 321 | leak: 321 | leak: 321 | leak: 321 | leak: 321 |
| 19 a test that forks itself three times, 300 each, beside a rustc of 400 (test) | **WRONG** rustc: 401 | test: 301 | 4 test: 1206 | test: 301 | test: 301 |
| 20 a person's python of 700 with hours of data starts a solver of 650 (solver) | **WRONG** python: 702 | **WRONG** python, solver: 1355 | **WRONG** python: 702 | **WRONG** python, solver: 1355 | **WRONG** python, solver: 1355 |
| 21 make started from within an editor of 60: ten cc of 100 (cc, make, bsh) | cc: 200, 2x | make, 10 cc: 1009 | cc: 200, 2x | make, 10 cc: 1009 | 10 cc: 1004 |
| 22 a shell in the shell: an editor of 90, a server of 100, a watcher of 70, a script of 125 (script) | script; then server: 225, 2x | **WRONG** bash, editor, server, watch, script: 389 | script; then server: 225, 2x | **WRONG** bash, editor, server, watch, script: 389 | **WRONG** editor, server, watch, script: 386 |
| wrong of 22 | 10 | 8 | 11 | 8 | 7 |
| innocent programs ended | 12 | 21 | 27 | 21 | 17 |

They are my judgement as theirs are theirs. The ones I would defend least: 04 and 10 (a large database that has run all day is kept for a
build) and 17. Without those three, (d) has 7 wrong of 19, (a) 7, (b) 7, (c) 8: then no rule of the four stands out on my cases.

## Findings in the new code, ranked

**N1. A thread that `execve` has ended still carries out one call, in the new program (RUN in part).** This is the road through the one-step check.
Thread B enters a system call while thread A is in `execve` and waits for the process's lock (`mod.rs:275`). A finishes: `exec_kill_others`
asks B to end (`thread.rs:480`) but the PROCESS is not ending, so it is not marked. B now gets the lock, and `dispatch` does not ask whether
B is being ended before `sys::handle` (`mod.rs:275-279`; it asks after). So B's call runs in the new program:
- `clone`: `admit` sees no mark and lets a new thread in. It starts at an address of the OLD program. It is not asked to end, so its fault
  ends the whole new program (`note_fault`).
- `fork`: `register` sees a live parent that is not ending. A stray child of the new program starts at an old address.
- `munmap`, `mprotect`, `write`, `exit_group`: done to the new program (READ).
RUN (`b02`): the ended thread's `clone` answers a new thread, its fork a child. The lock wait and `dispatch` are READ. It was so before too, and I
missed it in the first report. Needs a threaded program that calls `execve` and a wait while it loads, which the disk gives.
Missing: ask `current_kill_armed` after the lock is taken, before the call.

**N2. The memory of a program that was just killed is not waited for (RUN, `b01`).** `kill` marks a program as ending, but
`oom::again` counts as "ending" only one ended for memory or one that has finished (`oom.rs`, the closure `ending`). A program touches a page
in the moment before the killed one leaves: a second, innocent program is ended for it. The new flag `is_ending()` says what is needed and is
not asked. A person who kills the hog by hand because memory is short meets exactly this.

**N3. Native growth is counted once only while ONE native program grows (RUN).** `DRAWN` is one number for all grants (`usermem.rs`).
- `b03`: two programs ask for 60 each; A has taken its 60; B gives up. B's 60 are subtracted from what A drew. The room reads 1 MB with 61
  there, and the 700 MB program is ended.
- `b08`: `frames::alloc_run_top` never counts what it takes in whole pieces. The two copies a window takes for its presents do so under a grant
  (`video/wm.rs`, `pace_frames_pair`). The old double count is unchanged there; `b08` ends the 700 MB program. The moment is very short.
- `b04`: memory the kernel takes for itself while a grant is open lets Linux programs that much too far: they stop with 512 MB free of which
  60 are promised, so 452 after it. Their comment says this one; it is small.
Missing: count what is drawn on the grant itself.

**N4. Four programs can take every pipe there may be (RUN, `b06`).** All Linux programs together now get 64 MiB of the kernel heap for pipes,
sockets and folders (`space.rs`, `KEPT_ALL_MOST`). Four with 128 socket pairs each have it all, and the shell's next pipe is refused though the
heap has 200 MB. Before, the floor came much later. Good for the native side, worse between Linux programs: nothing is left for those
that hold nothing yet.

**N5. The words about the ended one are untrue again (RUN, `b07`).** "It held 300 MB" for one of a family of 13; 0 MB came back. `size()` now
counts a shared page whole, which is right for "holds", but this sentence stands where a person asks whether it helped.

**N6. One folder at a time, without a bound (READ).** `do_open` waits for the turn in a loop with no time limit (`sys.rs`, `Listing::take`), its own
process's lock held. The holder's 30 s start again at every name. On a slow stick, one program listing a large folder stops every other
program's `opendir` for as long as it takes. No deadlock found: the holder waits for the disk only.

**N7. A child's thread id written into a space that is gone (READ, very narrow).** `clone_settid` may wait for the parent's page; the child can run, exit
and be swept, and the sweep now rests with the child's lock held (`space.rs`, `free_tree`). The parent finds the record, waits for that
lock and then walks a top table that is freed. It writes only if the frame has a new owner whose tables map that address. Needs both
`CLONE_PARENT_SETTID` and `CLONE_CHILD_SETTID`. Missing: is the child freed?

## My twelve

| # | Now | How I know |
|---|---|---|
| 1 fork in flight at the end of a run | **closed**, all roads I tried; the mark is set first and asked in the one step | RUN `a12`, `f21`; `mod.rs` READ |
| 2 clone in flight when ended | **closed** for a process that ends; `execve` is another road (N1) | RUN `a04`, `a13`, `b02` |
| 3 size shrinks with each fork | **closed for what is shown**; the choice still uses the stale share while a lock is held | RUN `a01`, `a02`; `a03` red |
| 4 native growth counted twice | **closed in the probed state only** (N3) | RUN `a08`, `b03`, `b08` |
| 5 sharing makes a large one small | **not closed**, waits for the rule | RUN `a05`, `a06` red |
| 6 kernel heap | a **closed**, at a price (N4); b **closed**; c **closed** (asked where it is taken); d **half**: the volume's own list is still built before anyone asks; e, f **not closed** | RUN `a09`, `f25`; rest READ |
| 7 orphans | **closed**, and the limit is per parent now | RUN `a10`; READ for a parent that never waits |
| 8 the only mapper of a file | **not closed**, waits for the rule | RUN `a11` red |
| 9 the limits can be passed | **closed**: counted again in the joining step | READ `table.rs`, `register` |
| 10 few pages spoil many pieces | **not closed**; half the reserve now stays whole always, which guards surfaces better | RUN `a07`: still 520 MB of 4,061 |
| 11 a small one ends though memory comes back | **not closed**, code unchanged | RUN `b05` |
| 12 long work, interrupts off | **closed** for fork, unmap, sweep, reckoning; **not** for writing a dead program's file pages home (`table.rs:480`, no pause), nor the search for several pages in a row | RUN `f17`; rest READ |

Of the smaller things (13): the late card, the button's words, "holding nothing", the claim in `clone_settid` and `mremap` stand as they were.

**My tests in their tree.** All 13, same names, none ignored; `a14`, which only prints, too. Two changed, `a04` and `a13`: both took it for granted that a
thread is made, and theirs also accept none. That is a fair change: my originals stop at that line with a panic, not at my assertion. The
hook I had put in `pause` came along. Eight are green (a01, a02, a04, a08, a09, a10, a12, a13), as they say. Of the eight, four are closed only in
the state my test used or have a road beside them: a02 (the words, N5), a04 and a13 (N1), a08 (N3).

**Their suite:** 54 tests, **49 green, 5 red** (a03, a05, a06, a07, a11), as they say; about 60 s here, 48 of them the table. The red ones are red at my
assertions. The stated reason holds for a07, and for a05, a06, a11 as far as the kernel's present choice goes. For a03 the reason is the lock.
None of a03, a05, a06, a11 as written turns green by (d) (above). In the older tests, changes follow the new interface; I found none weakened.

## Held

- **The one-step check, by fork and clone.** Tried: the ender between the space and the record; between the record and the start of the task (the
  switch is in the list from birth, so it is asked and never runs); a fork with nothing to rest on; a thread's `exit_group` while
  another is in `clone`; a second run beginning while one process of the last is still in a call; `kill` of a group with a child in the
  making. A child cannot join after the mark, and memory waits for the last task by its own word instead of 50 ms.
- **A task that leaves without saying so.** `exit`, a fault, a reap and the death by stack guard all pass one of the two marks.
- **Rests in the middle of a walk.** Fork, `mremap`, unmap and the sweep flush before they rest, keep the lock, and are not ended there. A kill in
  a rest undoes or leaves the rest to the end (their `f17` tests; the random test over all calls).
- **Two that look for the largest at once:** one lock, taken only if free, kept over the rests.
- **The table of sleepers** grows; who finds no slot does not sleep. The case I looked at and could not break in the first read is gone.
- **The row no Linux page breaks** costs Linux programs nothing (their `f20`).

## Not read, not checked

- `selfbuild*`, `history`, `writepause`, `writeyield`, `meta.rs`, the volume's `read_dir`, `ldso_core`, aarch64. The ledgers and design texts.
- `exec.rs` without a page list: I ran their `f19` and read the diff, no more. The output in turns: read, and their `f22` run.
- Whether an allowance of the 64 MiB can be lost for good by a program that ends holding a pipe on its stack: I found no recipe.
- No rule was tried while programs grow, nor with a second asker, by them or by me. No boot, no timing on a machine.
- One slip of mine: a test line of my shell made and removed one empty file in `/tmp`.
