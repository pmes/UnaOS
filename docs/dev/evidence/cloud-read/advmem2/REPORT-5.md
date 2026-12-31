# Fifth read: `exec-linuxmem` at 6c36ddf0a

**(6) Nothing here should stop the boot.** Q1 to Q3 below should be cured before a program with threads is trusted to call `execve` itself.

**A compiler start does not hang. The wait counts by process number, not by address space.** `exec_kill_others` goes over `of_pid(info.pid)`
(`thread.rs:86-90, 500-511`), and `info` is the caller's own record, found by its own top page table (`table.rs:420`).
* `fork`, `vfork` (`sys.rs:1401`) and `clone`/`clone3` with `CLONE_VM|CLONE_VFORK` (`proc.rs:114-117`, `thread.rs:346`) are all one thing here:
  `proc::fork`, a copy-on-write child with a space and number of its own. It has no thread records, so it is alone at once. READ; their
  `thread.rs` RUN: a child of a program with 4 tasks is alone on the first ask, and none of the parent's threads is asked to end.
* The parent is **not suspended**: its call returns at once. Its memory cannot go, for `execve` empties the child's space only (`proc.rs:223`). READ.
* One old difference stays: a parent that reads the child's `execve` error from shared memory (glibc's `posix_spawn`) never sees it. A missing
  program then looks started and ends with 127. musl and Rust's own fork path use a pipe. READ for the copy, PAPER for the libraries.
* A thread of a many-threaded program calling `execve` itself is the case the wait is for: below.

Evidence: RUN = their `choice.rs`, `holders.rs`, `oom.rs`, `table.rs`, `thread.rs`, unchanged and together, over my stand-ins
(`built5-test.rs.txt`, `built5-output.txt`, `cases-fifth.txt`). `execve`, `dispatch`, signals and the scheduler are READ only. Nothing ran in time.

## 1. The wait of `execve`

| pressed | answer | |
|---|---|---|
| in a futex, a pipe read, `wait4` | leaves: these are loops that yield; an ended task is dropped at its next switch-out | READ |
| waiting for the disk or for memory in a page fault | leaves when that wait is broken off; its bound is stated as 30 s in a file I may not open | READ |
| spinning in ring 3 | leaves at the end of its time slice | READ |
| stopped | there is no stopped state here; SIGSTOP does nothing (`proc.rs`, `fatal_sig`) | READ |
| a new thread after the count | cannot be: the count is made anew at each pass under the process's lock; one that was asked to end gets -EAGAIN for clone, and its fork is refused | RUN |
| two threads call `execve` | the first to reach the count wins; the other is not let in again (`thread::begin`). They cannot end each other | RUN |
| a fatal signal, Ctrl+C, or the memory rule choosing the program | the waiting thread ends with it | RUN for the end, READ for the ways to it |
| a lock held while waiting | none; the process's lock is given back at each pass | READ |
| bound | **none in the code, and the caller is told nothing.** I found no thread that never leaves, and the wait can be killed. One log line after 60 s would do | READ |

**My three ways:** all three are shut for the *other* threads, not only narrowed: each counts until it has left its core or has written its zero.
What is left is older, or comes with the wait:

* **Q1, new. After the others were asked to end, `execve` can still fail.** Each pass does the whole call again: path, arguments, file, writing
  mapped pages home (`proc.rs:153-218`). A busy disk (-EAGAIN), a low kernel heap (ENOMEM, `sys.rs:1302`) or a failed write (-5) on a later pass gives an error to a program
  whose threads are gone, with whatever locks they held. Linux ends the program there. Cure: once anyone was asked, an error ends the program. READ.
* **Q2, old. A dead thread's futex record lives on.** It is dropped only with the process, and the page table address stays the same. RUN: the old
  program's waiter takes the new program's wake of 1 at the same address. There a thread can sleep for ever. Cure: at the point of no return
  drop every futex record of this space.
* **Q3, new in size. A caught signal that comes during the wait is lost.** `interrupts` ignores it, `exec_reset` clears the handler, `deliver`
  then drops the signal (`signal.rs:278, 459, 336`). On Linux it stays pending and SIGTERM ends the new program. READ.
* Narrow and old: the caller's own `clear_tid` survives, so a new program without a libc has 4 zero bytes written at an old address when that thread
  exits (RUN). A parent's late `CHILD_SETTID` store can land in a child that has called `execve` already (`sys2.rs:89-92`, READ). After
  `execve` by a second thread `getpid` and `gettid` differ (RUN).

## 2. "Once"

* **What holds it:** one number beside the rest (`oom.rs`, `Rest::spared`), not a mark on a program. It is cleared by any choice that is not a
  sparing one, at the end of a run, and by a second shortage after the minute. READ.
* **No cell of mine moved.** 22: **1/3 with groups, 2/6 without**. 27 of their 28: 0/0 both ways. RUN.

| sequence (RUN, same with and without groups) | ends, in order |
|---|---|
| editor of 300 starts its helper of 200 again for ever (q1) | helper, helper, **editor with helper** |
| editor of 100, helper of 200 (o1) | the helper each time, **for ever**: the helper is the whole branch, so there is no rest |
| two such editors taking turns (q2); a stranger ends between (q3) | **the count begins again each time**: q2 never ends an editor |
| editor of 300 starts two hogs within the minute (q4, q5) | helper, hog, **editor with the second hog** |
| two hogs that are strangers to the editor (o5) | hog, hog |
| the spared rest grows itself (q6) | the rest: right |
| the same branch in two runs (q7) | the second run is as the first: right |
| what went alone is stuck (q8) | **an idle program of 150**, then the editor of 300 |
| a shortage every 50 s (q11) | the editor at 100 s: **each choice starts the minute anew**, the text says one minute after the first part |
| a build in an editor's terminal, cargo starting the next rustc each time (q12) | rustc, rustc, **editor, shell, cargo, all rustc** |

So "once" does what it says, but it is **no bound** on "for ever" (o1, q2). I accept that: every shortage still ends a helper of 128 MB or
more, so the others go on. q4 and q12 are the price at the third ending. q12 needs a build that goes on after a compiler died. Say in the text
that the minute slides. I would keep 1.

## 3. Code against text

| was | now |
|---|---|
| only equal copies (D1) | **one**: the code moved; one copy ends (RUN p1) |
| case 14, who is next (D2) | **one**: both moved; nobody is next (READ; first part RUN) |
| shared with its own copies (D3) | **one**: the code moved; no helper ends for the server of 300, the run does (RUN w1) |
| the 128 MB record (D4) | **one**: the code moved (READ) |
| an asker ends itself (D5) | **one**: the text moved (READ) |
| marks and the ending check | **one**: marks are set under the table's lock, where a fork is let in (READ; RUN in every case) |
| the rest unasked; pids come again | **one**: cured (RUN r1, q7) |
| **new:** the length of the minute | **two**, as above |

## 4. `setpgid` and `setsid` (RUN, their `table.rs`)

* Right by the standard as I know it: a stranger, a parent or a sibling cannot be moved (-ESRCH), one's child after `execve` neither (-EACCES), nobody
  across sessions, no group that nobody has (-EPERM). A group's head gets -EPERM from `setsid`, and a fork of it succeeds.
* No call is left that moves *another* program, but for one's own fork before its `execve`, as the standard has it. Oneself into a neighbour's group works: their third case.
* Job start from both sides works in either order. When the child was faster and has called `execve`, the parent gets EACCES and the group stands;
  shells ignore that (PAPER). The first of a pipe that has ended still holds its group until it is waited for.
* The first program is head of its session, so `setpgid(0,0)` gives it -EPERM, as on Linux. I know of nothing at a shell's job start that breaks.

## 5. The two probes (by their text; the code of grants is not in my paths, so PAPER)

* **Probe 1 (b03, if the order is theirs): the demand is wrong, their argument holds.** With no page left somebody has to end. Let it touch the page
  while the 61 are there, and keep a second half: at none left, one ends.
* **Probe 2 (b04): the red is true, leave it red.** 60 promised are not kept when the same task takes 60 otherwise. The harm is bounded: the native
  program draws on the reserve of 512, no Linux program is wronged. Not worth a change before the boot; write the limit into the text.
