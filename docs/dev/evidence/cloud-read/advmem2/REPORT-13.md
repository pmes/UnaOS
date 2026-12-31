THE LOST PAGES: CLOSED
(B) Every other commit closes what it answers; two low faults came with the cures, a line or a condition each.
(C) Version 2 applies, leaves native starts alone, and gives back once; but it is not needed: leave it out.
(D) Version 4 takes nearly all; step 0 not yet as a whole, step 2 not yet; at 8 GB none of steps 0 to 2 changes what the owner sees.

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

## D. Design version 4

| my point (REPORT-11) | version 4 | do I still hold it |
|---|---|---|
| G to 0 before the new name goes into T | TAKEN (section 6), word for word | closed |
| how a waiter knows the holder is gone | TAKEN (section 8) | **no: I asked for too much**, below |
| the chooser's note must not rest on the lock registry | TAKEN (section 7: a `Sole`) | closed |
| `move_current` must be able to refuse | TAKEN: "the task stays where it is" | closed |
| 8 GB for two jobs is to be measured | TAKEN, with my figures | closed |
| 2.5 GB a job is below what real Linux needs | TAKEN: "Until question 5 has a figure, 6 GB means one job" | closed |
| step 1 stops itself on 6 GB; 16 GB not named | TAKEN (section 10) | closed |
| 2,657 or 2,647 s | EXPLAINED: two spans of one run | closed; it was no slip |
| the open sentences | TAKEN, all eight. `munmap` answering -EIO is so today (`vm.rs:1209`) | closed |
| rows for the volume | NOT TAKEN: "a text of their own, after the storage round" (line 8) | I hold **one** of my four: read outside the lock, as `MOUNT-SPIN.md` 10 has it. The ticket queue and the clock that starts anew in it I withdraw: machinery before a figure |
| `diskwait.rs:23`, "of its core" | NOT TAKEN: in no row | held: one row, or one word in that comment, for step 1 |
| 22,280 commits drawn by lot | NOT TAKEN | held only as something for step 1 to count |

**New and unread: the look-up of the lock's holder (section 8).** A number in each lock, a number beside each switch, two lists searched, a special case for a holder that is no Linux task, two looks that must agree. The fault it cures is real but small: `lk` lets go of a waiter after 30 s
because "then the holder is gone" (`fd.rs:236`, `:248`). A living holder can take longer: one that waits for memory goes on for 4, and when files are being written 11, times 30 s (`oom.rs:26`, `:210`). **Plainest cure: that one constant, 12 times `BOUND_MS` instead of once.** No look-up. The price: after a death with a lock, a
program that is asked to end stays 6 minutes, not 30 s; that needs a fault in the kernel first. The rest that is new (the 30 s stand still during a choice, the saved CS, bytes by bytes) is right as written.

| step | verdict | the one thing missing |
|---|---|---|
| 0 | **NOT YET as a whole** | a go for step 1. Sound to build, but section 4 is by its own title what is "right today only because there is one core": on one core it cures next to nothing. Two rows bite today: row 4 (the constant above, one line, now) and row 1 (the choice of who ends, masked: 0.18 ms at 12 programs, 4.3 at 100; no build here has had more than some hundred in all) |
| 1 | not to be built, and the text says so (line 8) | clear enough in the head, but not where a builder looks: the row of section 10 says only "off by default". One line there: not before the volume's text, the owner's order, and the locks between a key and the screen, "still unread" in section 11 |
| 2 | **NOT YET** | step 1, and its figure that two jobs fit in 8 GB |

## What he would see at 8 GB

**Nothing, from any of steps 0 to 2, on a self-hosted kernel build.**
* Step 0 makes nothing faster. Step 1 is off by default, and one job on another core is still one job.
* Step 2 tells cargo two only when 6.4 GB are free for programs. On paper 6.9 GB are, in a guest of a full 8. A laptop sold with 8 keeps some for its firmware and, from general knowledge, for its graphics: then it is one job, by the design's own rule. And the last, largest crate is one rustc whatever the cores.
* At 16 GB it could be up to four jobs and at most twice as fast, on paper.

So this line of work is for a machine with 16 GB or more. For 8 GB the thing to do is section 13's question 5: measure what `codegen-units` and `debuginfo` do to the peak and the time of the last crate. That is a line in a build profile, with nothing in the kernel.
