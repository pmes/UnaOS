# advmem, third read: the table of rules, and the code at e71e83582

Read on this branch at the merge 79075dd7de. Nothing was booted. Paths are under `unaos/crates/kernel/src/`; `L/` is `arch/x86_64/linuxabi/`.
RUN = done in a host test over the kernel's own files; READ = by reading alone; PAPER = about code that does not exist. My tests are
`probe3/table.rs` and `probe3/code.rs`; what they printed is `probe3/OUTPUT.txt`. Of `advtests.rs`, which holds another reader's tests, I read
only the five red ones.

## Verdict on (d): build it, with five named changes

It is the best of the four on all cases together, and it never ended a run for a hog the way "half" did. On my cases alone it is no better
than (a) or (b). Its weak clause is the one about the copy, and one small change there repairs three of my five misses and breaks none of the
28. But it must not be built on today's reckoning: with that, the best rule picks the wrong program whenever the hog is in a system call.

1. **Measure a copy against its like, not against the rest of its unit.** A copy ends alone when it holds 128 MB by itself (in the first unit:
   any amount) *and twice what any other copy of the unit holds*. RUN: wrong cells on my 16 go from 5 to 2, on the 28 they stay at 1, and a
   bomb of equal copies ends whole instead of one copy at a time.
2. **Count programs that are in a call.** The hog that reads a file holds its own lock. A counter that respects the lock leaves it out and
   picks the editor (RUN). The books have to carry the figure; the walk cannot.
3. **Count a fork that is under way.** Fork now rests every 4,096 pages (new since abc9db563), and other programs run in the rests. Half-way
   through a fork of 800 MB, 400 MB had a second holder that is in no table yet (RUN). Those holders belong to the parent's unit.
4. **Say what happens to the first program, and make words and code agree.** The text says the first unit "is left for a smaller branch too,
   unless it holds F itself". The code leaves it only for a *larger* branch or one of at least F (`victim.rs:112`). A first program of 126 MB
   with a tool of 120 is ended by the code and spared by the words (RUN). Also, when the first program ends, the kernel ends the whole run
   (`L/mod.rs:608`), so every cell where a rule ends only the first program should say that everything ends.
5. **Keep 128 MB fixed; do not tie it to the reserve.** See "The two constants".

## The table

**Checked by a prototype of my own.** It keeps for each frame the set of its holders and gives a group the frames whose set lies inside it. I
wrote it from the text, not from their code.
- All 28 cells of all four rules came out as theirs: 8, 6, 5 and 1 wrong. RUN.
- On the first pick, 52 cases by four rules, one of 208 differs: the one in change 4.

**Did the loosened "wrong" hide a miss?** With the older, stricter count the 28 give 10, 6, 6 and 3. For (d) the two extra are the two rows
just under F, where the hog of 127 MB goes first and the editor after it. The new count is fair: the guilty one had gone, and the rule was
still 1 MB short. What it hides is the constant, not the rule: one more MB on the hog, and the editor lives.

**Three things in the 28 that favour (d):**
- *Nine orphans of 120 and an editor of 100* is right by the sizes chosen. With 110 and 120 the editor goes first, by (a), (c) and (d). RUN.
- *Twelve jobs of 34 and cargo 40* counts `cargo` as one a person would let go. In the swarm rows the same `cargo` of 40 must live.
- No row had a copy that runs wild inside a large family. There (d) is at its weakest.

## My cases

MB; `may` = whom I would let go, by my own judgement. **W** = wrong as they count.

| Case | may | (a) | (b) | (c) | (d) |
|---|---|---|---|---|---|
| R1 kernel build at its peak: cargo 300, rustc 3,050, 60, 40; editor 60 | rustc, cargo | rustc | rustc | rustc | rustc |
| R2 linking: rustc 1,500 waits for cc, whose ld has 900; editor 150 | rustc, cc, ld | rustc | rustc, cc, ld | rustc | rustc, cc, ld |
| R3 a database of 400 kept running, a test runner with eight jobs of 60 | runner, jobs | **W** db | runner, jobs | **W** db | runner, jobs |
| R4 browser 250, nine forked tabs of 40, one at 500; editor 200 | that tab | tab | tab | **W** all of it | tab |
| R5 the same, the wild tab at 240 | that tab | tab | **W** all of it | **W** all of it | **W** all of it |
| R6 database with 500 shared, eight backends of 10, a query of 450; editor 300 | the query | query | **W** all of it | **W** all of it | **W** all of it |
| R7 a store of 900 saves through a forked copy, 540 rewritten meanwhile | the copy | copy | **W** both | **W** both | **W** both |
| R8 python 600 with three forked workers of 90; editor 200 | python | **W** editor | python, workers | python, workers | python, workers |
| R9 a debugger of 350 with its program, 300 and growing | the program | **W** gdb | **W** both | **W** gdb | **W** both |
| R10 a launcher starts a tool of 700 and is gone; file server 120 | tool | tool | tool | tool | tool |
| R11 editor 500 with a terminal in it: cargo 50, two rustc of 150 | rustc, cargo | **W** editor | **W** all | **W** editor | **W** all |
| R12 editor 150, its language server 1,200 with cargo 60 and rustc 340 | server, cargo, rustc | server | server and below | server | server and below |
| R13 tmux in the background, three shells: vim 60; cargo 150, 3 rustc of 150; node 120 | rustc, cargo | rustc | rustc | rustc | rustc |
| R14 xargs with eight converters of 45; editor 100 | xargs, converters | **W** editor first | xargs, converters | **W** editor first | xargs, converters |
| R15 a server whose first process is gone: five copies of 60, one of 400 | the one | the one | the one | **W** all copies | the one |
| R16 make in make: three cc of 200; a test server 150 | cc, make | cc | cc | cc | cc |
| **Wrong of 16** | | **5** | **5** | **9** | **5** |

- **On my cases alone** (a), (b) and (d) tie at 5. They fail in different places. (a) ends a bystander because a family looks small (R3, R8,
  R14). (d) ends a whole family because one copy is not "most" of it (R5, R6, R7). R9 and R11 beat all four.
- **On all 44 together:** (a) 13, (b) 11, (c) 14, (d) 6. With change 1, (d) has 3. (d) wins.
- In R9 and R11 the program that grows sits under a steady program that is larger. No rule that looks at one moment can see who grew.

## The two constants

RUN, eight cases just at the edges (`EDGE`): (a) 4 wrong, (b) 5, (c) 6, (d) 4 by its words and 5 by its code.
- **"At least what its top holds itself".** An editor of 130 with one tool of 129: both end. With a tool of 132 only the tool would. So a
  program that hangs a heavy tool under a slightly heavier parent takes the parent with it. The other way round it is worth little: a hog
  that keeps 500 and gives its child 505 loses the child and lives, and half of its memory did come back.
- **"Most of its unit".** A copy of 199 in a server of 200 takes the server with it; one of 203 goes alone. Change 1 removes this edge.
- **128 MB, just under:** three cc of 127 under a small `make` end the build; at 129 one cc would go.
- **128 MB, a bomb of copies just over it.** A parent with nothing keeps seven copies of 130 MB and starts a new one for each that ends. Twelve
  rounds of (d) ended twelve copies, and the parent lived. With change 1 the first round ends the unit.
- **Other values.** Wrong cells of (d) with F at 16, 32, 64, 128, 256, 512 MB: on the 28 it is 0, 0, 1, 1, 2, 2, and on my 16 it is 5, 5, 5, 5,
  5, 7. A smaller F also asks for less to come back, so the low end flatters itself. From 256 up it gets worse.
- **2 GB machine:** 128 MB is a quarter of the reserve and 1/12 of what Linux programs can have. 16 programs that fill it have 96 MB each, all
  under F, so the walk will usually stop at a parent. That is harsh and I think still right: ending one of them would not help.
- **64 GB machine:** the reserve is 8 GB, so "a quarter of the reserve" would be 2 GB, far past where the rule gets worse. Fixed at 128 MB,
  one ending may give back very little of 56 GB, and several may follow. That is the better of the two. PAPER.

## Time: what the books would have to know

PAPER, but for the figures. For "what comes back if this unit and all below it end" one needs, for each frame, whether all holders are in
the subtree. Private frames are never in two units, since `execve` starts empty; both prototypes assert or show it in every case. So:
- **Exact, and easy:** private pages and page tables, one count for each unit. Up in `take_frame` and `new_table`, down when `free_frame` finds
  no other holder. That holds through `fork`, `exec`, `exit`, `munmap`, `madvise`, `mremap` and shared anonymous memory, which only a fork
  shares.
- **Where it goes stale:**

| What | Why |
|---|---|
| what a copy holds by itself | a frame that falls from two holders to one: the count says how many, not who is left. In R7 the copy took no frame since its fork, so its books say 0, and its end gave 541 MB back (RUN). |
| pages of files | the same when two units map one page and one lets go. The cache is a holder too and must not count. |
| a fork under way | pages are shared before the child is in the table, now with rests in between |
| the heap charge | a pipe stays with the program that made it, also after that one has ended (second report, H) |
| the chain of units | a unit's place needs the units above it, also dead ones. A program that calls `execve` over and over makes a new one each time; the chain must be cut short or it grows without end. |

- **Between the look and the ending there must be no rest.** `register` asks only whether the *parent* is marked. If a member forks after the
  list was made and before its own mark, the child is missed. `end_run` has a flag for that (`over`, `L/table.rs`); a subtree would need one.
- For the walk: with rests it is no snapshot, and without them it holds the core for tens of milliseconds. So books, not a walk.

## Code findings, ranked

### 1. A program in a call is still passed over (C and D of my second report, the choice)
RUN. `rustc` with 260 MB that had forked twice was in a call: `cargo` with 150 MB was ended. This is their red `a03`, and (d) alone does not
cure it. The shown size is right now.

### 2. Threads that `execve` ends never give their places back
RUN with a thread table of the kernel's own code; not from these commits. `exec_kill_others` (`L/thread.rs:480`) asks the threads to end, but
only a thread that ends by itself, or by a fault, gives back its key, its FS entry and its FP slot (`:348`). A program that makes one thread
and calls `execve`, over and over, gets EAGAIN for the 65th thread. READ: the FP and FS tables have 96 places for all programs, so two such
programs would stop everybody's `fork`. Missing: `release_key` for each of them.

### 3. A native grant can be forgotten in the room of Linux programs
RUN; needs two cores. `drawn` counts every frame taken while *any* grant is open, a Linux page's too (`usermem.rs:443`), and only the end of a
native grant clears it (`:464`). After the kernel took 64 MB while a Linux page was being asked for, a native grant of 60 MB took 0 MB of the
Linux room instead of 60. Linux programs can then take what a native program has just been promised. It is right again after that grant.

### 4. A process of the last run can take a child from its parent in the next
RUN for `finish`; READ for the road. `finish` now calls `orphans` by number (`L/table.rs:102`), and numbers start again with each run. A process
that a disk held in its exit call after its run was over (`end` waits for the process's lock, `:543`) ends later and gives away the children
of whoever has its number now. The new parent's `wait4` then answers that it has none. Rare.

### 5. Room that is told but not there
RUN, with a layout I made. No Linux page may lie in the new row of whole pieces (`frames.rs`, `ROW`). If native programs have broken pieces of
it into pages and given most back, those pages count as free. Linux programs were told 39 MB of room, and a page was refused. A program would
be ended although the budget says there is room.

### 6. Two programs can hold every pipe there is
RUN. The limit for all, 64 MB, is two programs' 32. A third gets no pipe and no folder, for as long as the two like, and nobody is ended for
it. The heap itself is safe now.

### 7. Smaller
- READ. The file system's list of a folder has no limit, as they say. One listing at a time keeps that to one folder, not to a size.
- READ. Still as in my second report: Ctrl-C in the shell window ends the run's own loop and leaves `ACTIVE` set (I); 12 rows in Activity; words
  pushed out of the terminal buffer without a note; a 1 MiB buffer for write-back that is refused is called a busy disk; kept pages dropped
  ten times a second while the heap is low.

## My A to J

| | Now | By |
|---|---|---|
| A, thread or child made while ending | closed: `clone` answers EAGAIN, the 300 MB come back; a child refused late leaves no page behind | RUN |
| B, output that never ends | closed: 512 lines a turn, and with `flush` only what was there at the start | RUN |
| C, hiding behind idle children | open, waits for the rule | RUN |
| D, wrong sizes | the shown size closed; the choice open (finding 1) | RUN |
| E, ended children | closed, for each parent and after a fault; finding 4 is new | RUN |
| F, the typed line | closed | READ, their f22 |
| G, one file mapped five times | closed | RUN |
| H, the kernel heap | the heap closed; the limit for all can be held by two (finding 6) | RUN, READ |
| I, Ctrl-C in the window | open | READ |
| J, smaller | the loader's record closed; the rest open | READ |

**The one-step check.** I found no road past it for a new task: `fork`, `vfork` and `clone` go through `register` or `admit`; the first process
goes through `register` too; `exec` makes none. A process left over from the last run is refused as well, since its own mark stays. `exec` asks
only before the old image goes. That is enough, because an ending program is given no more pages.

**`KillSwitch.left`.** Set in `sched::exit`, which a normal end, a fault and a kernel stack overflow all go through; a kill sets `reaped`. I found
no other end. A waiter without a slot no longer sleeps. The cost is that `again` then ends the one that asks (`L/oom.rs:80`), so with a full
kernel heap a small program can end for a large one. `fd::lk` without a slot still yields unprotected.

## Their red tests

RUN of each layout under the four rules. All five start their programs directly under process 1, and in four of them that is the hog or
`cargo` itself.

| Test | Waits for | Under (d) |
|---|---|---|
| a03, hog of 300 in a call | the rule, they say | **stays red.** The hog is the first program and holds F, so everything ends, `cargo` too. It also needs change 2. |
| a05, family of 300 | the rule | **stays red**, for the same reason |
| a06, twelve of 34 and `cargo` of 40 | the rule | green, but only because `cargo` is the first program there. Under a shell, `cargo` goes first. |
| a11, mapper of 300 | the rule | **stays red**, as a03 |
| a07, a few pages shut the pool | whole 2 MiB pieces | red for that reason |

So "red until the rule is built" is true of one of four. The layouts contradict the kernel: when the first program ends, the run ends. The
tests should have a shell on top. **On a06:** it asserts that `cargo` lives. With everything typed into one shell I would not demand that. All
are small and none is the cause, and their table says so too.

## Counts
- Theirs: **49 passed, 5 failed**, 65 s, as they say.
- My first report's and second report's probes that apply: as in the table above.

## Held
- **160,000 random calls** again, with `mremap`, file mappings, a new image and threads: pages, tables, budget, free bytes and idle pages right;
  the sum of the shares against the frames within 16 KB; 1,136 bytes of heap over the start.
- **56 sweeps inside the rests of a sweep** of 900 MB: nothing freed twice, books right.
- **A fork ended in its first rest:** no child, no page lost, and the parent's pages are its own again.
- **A task that is on the list and has not run yet** keeps the memory from going back.
- **An orphan cannot leave its branch** under the rule by units: its place comes from who started it, and no call changes that (R10, R13).
- **The image laid out by pieces** and the growing table of slots: read, nothing found.

## Not read
- The other tests in `advtests.rs`, and everything under evidence but `VICTIM-RULE.md`.
- `ldso_core`, the file systems, and aarch64.
- `drivers/block.rs` beyond its changed lines.
- No case has programs that grow, or a second asker while the first one ends. Neither table says anything about that.
