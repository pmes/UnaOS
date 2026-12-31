THE LOST PAGES: CLOSED
(B) see below
(C) see below
(D) see below

# REPORT-13: `exec-linuxmem` at 4483fda51 against REPORT-11 and REPORT-12

READ or PAPER throughout; nothing built or run. The other seat's second look was not seen. RAN means theirs. Files without a folder:
`unaos/crates/kernel/src/arch/x86_64/linuxabi/`.

## A. The lost pages

**CLOSED: no way is left by which changed pages of a mapped file go without being written, or without a word.** The cure is the one I named, `gc`'s: write, stay while busy up to 30 s, tell
(`table.rs:646-663`). The leak their reviewer found is closed with it: an entry leaves the list only when `freed` (`:665`).

| how a program comes there | its pages now |
|---|---|
| run's end, `alone` answers None (`:954`) | written by `left_settle`; READ |
| Ctrl-C or the time limit, or a first program that ends well with a task still in a call (`:957`) | the same; READ, and s06, s07, s11 are theirs |
| settled between the last sweep and the table's end | stays listed (`:643`, `:665`) |
| left from an earlier run, then Log Out | the Log Out finds it (`:973`) |
| last task dies of a fault in ring 3 | the ordinary sweep; it never needed the list |
| last task dies in the kernel **with the program's lock** | **dropped, with a word:** nobody can reach the pages; memory stays; told once, after 30 s, and only if it had a file to change (`:632-639`). No plainer way to save them |
| kernel heap empty while writing home | fewer pages at a time, then counted as busy: kept and tried again (`vm.rs:711-730`). The list of changed pages itself (`vm.rs:661`, up to 64 KiB) still cannot be refused: as before |
| disk busy, volume paused | kept and asked again at each pass, up to 30 s, then dropped and told |
| disk error, no room | dropped at once and told, as in `gc`. The text calls this "another try may land" (`filewait.rs:34`), but nobody tries. Not new |
| volume refuses writes until it is checked | dropped at once and told: no try can land |
| the call ends after the Log Out | a UnaFS file is written, as the person it was opened for; a file in a FAT home is refused (`fs/pathauth.rs:723`) and told at the next sign-in |

**What it holds while it writes.** The sweep's mark, the dead program's own lock, and its caller's slot: nobody alive waits for the first two. Not the list's lock. Not masked by itself; the core is let go
after each write of at most 256 pages. Underneath it takes the volume's lock like any writer.

**It has built one small wait of its own: its caller's.** The write has no bound in time when the disk is slow but not busy, and whoever settles stands there until all is home. Four places settle:

| who | matters? |
|---|---|
| the next `linux` command (`mod.rs:383`) | no: it should wait |
| the log's worker (`fs/removable.rs:196`) | little: the log on disk and the arrival of a stick wait meanwhile |
| **a sign-in** (`fs/users.rs:906` → `hung`, `mod.rs:964`), whose own comment says "never waited for" | yes, though rare: the worker is mostly there first |
| **Restart** (`power.rs:338`, `hung` again) | yes: `hung` is there to find out that a program may hold a disk's lock and to write nothing then. It now writes before it asks, and can wait for that very lock |

**FAULT, low. Cure: delete one line, `settle_left();` in `hung` (`mod.rs:964`).** The answer does not need it: `left_in_call` counts only those whose tasks are still there, and the worker settles anyway.

**One plain limit:** Restart, or power lost, within the 30 s of a busy disk still loses those pages without a word. I looked no further into it.

## B. The other commits

| commit | finding | judged |
|---|---|---|
| 8fc1b3bb50 | lost pages; the leak (their M1); Log Out does not walk the list | **CLOSED** (`table.rs:621-667`, `:973`), with the low fault of A |
| d60917fdf3 | a dead task's lock is never told; exit 0 with pages lost | **CLOSED** (`table.rs:632-639`; `:646`). One low fault, below |
| e6858d3f70, thread | number left in memory of a refused thread | **CLOSED**: pages had first (`thread.rs:293`), number written after the start, masked (`:321`) |
| e6858d3f70, mark | `swept` rests on the lock registry | **CLOSED** (`tab.rs`, `Sole`): held only by a task that has a slot; the slot goes first in `sync.rs:772` |
| 4c4d2fc8c4, 4e0e1a5394 | a long string answers EFAULT; short strings empty the heap (their M4); `thread::of`, `replace`'s lists | **CLOSED** (`proc.rs:180-208`, `elf.rs:175-226`, `thread.rs:97`). 131,072 bytes with the zero is let through, one more is E2BIG. The total stays 384 KiB against Linux's usual 2 MiB; the text says why |
| 09c4d5eaf7, slot | last slot given and promised | **CLOSED**: `take` counts itself first, then looks (`drivers/parktab.rs:114`), the form my model 3 found clean. Two promises at once: closed by the rule "one caller at a time", which holds |
| 09c4d5eaf7, pages | giving back held the core 2.5 ms | **CLOSED** by their host figure. Four times as many rests; what that costs a build is not measured |
| tests h02, h03 | one left out a place, one could not end | **CLOSED** |

**What a cure broke, low.** A program that died with its own lock now stays on the list for good. From then on **every Log Out of that person waits its full 2 s** for it (`table.rs:978-1002`: `gone`, but the lock can
never be had) and logs "still leaving", which is not so. Cure, one condition: `write_home` passes over an entry whose loss has been told (its fourth field is `u64::MAX`).

## C. `try-spawn.patch`, version 2

**It applies to 4483fda51, all seven files** (`git apply --cached --check` on a separate index; nothing was changed). **Native starts are untouched:** in `sched.rs` it only adds lines, and nobody but the three Linux callers uses them.

| a start that fails at | what goes back | times |
|---|---|---|
| the Task's box, the stack, room in the queue or among the sleepers | box and stack by drop; the guard page is not yet touched | once |
| the push | the Task's drop maps the guard page back (`sched.rs:7838`), then stack and box; `prof` keeps a name under a number never used again | once |
| `clone_thread`, on either | the task off the process's list (`dismiss`), then `refused`: key, signals, registers, FS, floating-point slot | once |
| `fork`, on either | `never_ran`: files, loan, pages and tables, FS, registers, floating-point slot, the loader's record; the program's entry goes at the next sweep | once: under the mark, looks at `freed`, off the list last. Another sweep finds it not `gone` until then |
| the first program | the same, then the session is reset | once. Were the mark refused there, nobody would come after `reset_session`; it cannot be, for `run_path` is kept (`mod.rs:375-382`) |

Sound. **But I would not apply it: it is not needed.** That is my finding, and it goes against what I let pass twice. Every way to it asks first for a heap with **32 MiB free**: `fork`, `clone`, `vfork`, `clone3` at `sys.rs:1302`, a thread
again with its 44 KB (`thread.rs:268`), the first program when its strings are taken (`elf.rs:194`). A start needs some 44 KB in one piece. To be refused, a heap with 32 MiB free must have no hole of that size. For that the patch
brings a second copy of the scheduler's start, to be kept alike by hand, `dismiss`, and `never_ran`. **Plainest cure: the check that is there.** If a boot ever shows "no 44 KB with 32 MiB free", take the patch then; it is ready. (PAPER; with several cores the 32 MiB is still some 90 starts for each of 8 cores.)
