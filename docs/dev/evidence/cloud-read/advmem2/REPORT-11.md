# REPORT-11: design version 3, and the code it leans on (`exec-linuxmem` at d1b79ae01)

READ = read in their source. PAPER = reasoned or reckoned. MODEL = `model11.py.txt`, every interleaving of small state machines, sequential
consistency, no kernel code run (`model11-output.txt`). Nothing was compiled or booted. "v3:n" = line n of DESIGN-LINUXSMP.md. Kernel files without
a folder are under `unaos/crates/kernel/src/arch/x86_64/linuxabi/`.

## Verdict per step

| step | verdict | what must change first |
|---|---|---|
| before 0 | **build first** | (b), below: `left_settle` writes home before it gives back |
| 0 | **build**, one addition | say how a waiter knows that the holder's task "is no longer there" (v3:185) |
| 1 | **not yet** | rows for the volume (B below); `move_current` needs a place that can refuse; `never_ran` through `alone`; the promise's races; the owner's order (v3:53) |
| 2 | **build after 1**, sentence changed | "8 GB for two jobs" fits by about 0.5 GB (C): the figure is to be measured, not promised |
| 3 | **not as worded** | G while T names two memories (finding 1): one line, clean in the model with it |
| 4 | **waits**, as decided | nothing new |

## (b): changed pages of a mapped file, lost without a word

`left_settle` (`table.rs:603-624`) gives a program's memory back with no `writeback`, no `Home`, no `tell`. READ. It is **wider than the builder
says**. A program gets on that list in two ways at a run's end: another sweep has it (`table.rs:886`), or **one of its tasks is still in a kernel
call** (`table.rs:889-890`), which needs no second sweep and no busy disk. In both cases, once the run's table is cleared, the next `settle_left`
(`mod.rs:383` at the next run, `fs/removable.rs:196` from the main loop) drops every page written through `MAP_SHARED` that had not gone home. The
Log Out does not help: `write_home` walks the table only (`table.rs:904`), and its line "its run writes them when it ends, and tells" (`:926`) is then
untrue. What the program sees: nothing, it has ended. What the person sees: nothing, no notice and no serial line; the file has its old bytes, or a
mixture. **Smallest cure:** in `left_settle`, before `give_back`, the same six lines as `gc` (`table.rs:818-821`): `writeback(0, CANON_MAX, None)`;
busy and under `BOUND_MS` since the time in the list's own entry: `false`, it stays listed; else join the loss and `tell(&i.owner)` after the loop.
`tell` already keeps the news for the next sign-in when the session is over (`vm.rs:829-832`). Test: a program left with a task in a call, one changed
shared page, the disk busy once. **My part in it:** the first way is my own proposal in REPORT-10 ("on `None`, on the left list"). I did not look
at what settling does with mapped pages. That was my error.

## A. Version 3 against REPORT-10

| asked | answer | judged |
|---|---|---|
| a standing slot for each task | a count instead: "to have a slot means to be in a scope ... nobody's end clears its mark" (v3:182) | ANSWERED DIFFERENTLY, **sound in idea; they are right and my change was wrong.** The code has races, finding 3 |
| "still gives 128 MB" | "the lesser of 128 MB and what the choice reckoned for all of it" (v3:169) | CLOSED BY THE TEXT |
| flush: U | "with an exchange (`xchg`), not a plain store" (v3:136) | CLOSED BY THE TEXT; MODEL 1 clean |
| flush: G anew at each load | "store the value read before into G; only then take the old name out" (v3:134) | closed for pages in ring 3, **opens a hole for page tables**: finding 1 |
| a chooser that dies | "a lock with an owner, taken only by trying" (v3:162) | CLOSED BY THE TEXT. Its raised priority needs no undoing, it goes with the task |
| section 5's contradiction | "First, without the change ... Then under `lp`, no disk" (v3:118) | CLOSED BY THE TEXT, but for what `munmap` answers when the disk stays busy (E) |
| row 1 | section 7 | CLOSED |
| row 4 | v3:185 | first half ANSWERED DIFFERENTLY, sound once "no longer there" is defined; second half done |
| rows B-E | as row 4, second half | done in code, but for finding 3 |
| rows 8, 34 | "section 6, with U by an exchange and G set at each load" (v3:91) | closed for pages; finding 1 for tables |

**1. G cannot be compared while T holds two names (step 3).** MODEL 2, PAPER. A core goes from memory A (G = 900) to B (generation 6). Between "new
name into T" and "store into G", G is still 900. The core has loaded B and remembers one of its tables. Another core unhooks that table, raises B to 7
and asks v3:143's question: "a G of at least that number". 900 is. The frame is given away and the first core walks it. The text says so itself
two lines above ("never one memory's number used for another") but guards only the core's own question. Cure: **G = 0 before the new name goes into
T.** With it the model finds nothing. The other direction (G of B asked for A) is harmless: by then B is loaded, and that load flushed A.

**2. The promise in my words.** `PROMISED` is the highest number of Linux tasks that ever were to exist at once, plus 1, plus 8 on the way
(`table.rs:583-586`). It is raised before a task is made and **never lowered** (`drivers/parktab.rs:136`), nor does the table shrink. Tasks that are
not Linux's may take a slot only while their own count and the promise stay below the table's size.

| question | answer (READ) |
|---|---|
| who counts, when | `register` and `admit`, under the process table's lock: running tasks of the table, of the left list, 1, and 8 |
| released | never. So a task that dies "holding a promise" loses nothing: the count is made anew from who runs; its slot goes back in the reap |
| exhausted by those that never need one | yes: every Linux task counts, waiting or not. After a peak of 1,000 the promise stays 1,009 for good |
| a run refused with slots free | **yes.** The verb's own task is not named as a Linux task, so it uses `take` (`drivers/block.rs`, `ParkScope::open`), which leaves the 1,009 alone and asks the heap for a block |
| so a busy system cannot start `ls`? | only when the kernel heap refuses one block of 64 slots, about 3 KB (PAPER). Then nothing starts anyway. **Not a real loss** |

**3. Its races.** MODEL 3 and 3b; only while the heap refuses a block.
* `take` reads the promise, the promise is raised and finds room, `take` counts itself in: 65 owed of 64. Possible today, for a native task has
  interrupts open there. Cure: `take` looks again after it has counted itself. Clean in the model.
* Two promises at once: the smaller is granted because it sees the larger's raise (`:137-139`), then the larger fails and takes it back. Or the raise
  is not taken back, and the next promise is granted unlooked. Not reached today: both callers (`register`, `admit`) hold the
  process table's lock, also with several cores. Cure: grant only after a look at `size()`, and say in the comment that the table's lock is needed.

Harm in each: one Linux task may wait without a slot and be ended with its program's lock, as before SR11152.

## B. MOUNT-SPIN.md and the three findings

| finding | MOUNT-SPIN.md | design | judged |
|---|---|---|---|
| the masked spin | says what it waits for (points 1, 4, 5) and "Without a bound" (3). **No bound in time is proposed, and nobody is named who is refused instead**: with the cure a bound "is hardly needed" (10) | v3:221, no row in section 4 | WORDS ONLY |
| instant refusal of readers during a long write | half a sentence: "is told Busy at once" (5) | nothing | NOT ANSWERED |
| no queue | "No queue and no order" (1), "may lose again" (8) | nothing | seen, NOT ANSWERED |

Point 10 is right for reads of a pinned file, but it does not reach the walk to the file, path calls, a ciphered volume's commits, or the ticket.
Nothing says what becomes of the 30 s EAGAIN, or of the page fault that ends a program. `fs/diskwait.rs:23` ("no lock another task **of its core**
spins for") is **not a row**, though it is just what section 4 is a list of. Rows to add, all step 1:

| row | cure to write down |
|---|---|
| the volume's lock | a masked waiter tries for at most 1 ms, then gives up `MOUNT`, and rests as for a busy disk. Refused: the asker, never the holder |
| who is next | a ticket queue for commits, first come first served; the drawing task is not in it and keeps its own 1,500 ms bound |
| 30 s | counted from the moment one is **first in the queue**, not from the ask; a page fault goes on waiting while the queue moves, and ends the program only for a disk that does not answer |
| `fs/diskwait.rs:23` | "of any core"; and the list of who sleeps there with `lp` held, which section 5 has |

These cures are proposals of mine, not modelled.

## C. Section 13, memory

**Measured or reckoned.** The peak is measured (3,050 MiB). **Where it goes is not**, and the text says so: six questions. The section is honest there.

| figure | check (PAPER) |
|---|---|
| 3,050 MiB = 3.2 GB; tables 6 MB; `munmap` 50.6 s for 2,164,693 | right (3.198 GB; 6.2 MB; 23 us each) |
| 1,780 s and 1,340 s | right from 2,657 s. I was given 2,647 s: one of the two is a slip (it moves them by 5 and 3 s) |
| "a quarter less" for two jobs in 6 GB | 22 %. Right |
| "For the first, 2, 3 and 5 may be enough" | **not supported.** 2.5 GB is 2,384 MiB, below the lowest figure they have for the same crate under real Linux (2,537 MiB). 2 and 3 save only pages of files. So 5, the build's own settings, must do most of it |
| "Two such jobs need about 8 GB" | needs 6.4 GB; I reckon 6.9 GB of room (8 GiB, less an eighth, less the 0.6 GB that is gone at 6). Fits by 0.5 GB, with nothing for cargo or the kept pages. On a machine whose firmware keeps some of it: one job |

**What it says the work buys.** 6 GB: nothing, said plainly (v3:19). 8 GB: two jobs, at most 1.5 times as fast, on paper. 15 GB: four, at most 2.0
times. **16 GB is not named**; by my reckoning it is four as well, with about 1.6 GB over. The decision given to me ("8 GB or less buys
nothing") is not in the text; v3:19 and v3:203 still plan two jobs there. Also:
* **Step 1 stops itself.** It is to run 1, 2 and 4 jobs on 6 GB (v3:202), and "anybody ended" is a stop (v3:210), which v3:20 says will happen. Name the pairs that count.
* The reckoning already puts all calls one after another, so the 22,280 commits do not break the 1,780 s as a **best case**. They bear on the lot
  and the 30 s: about 8 commits a second, drawn by lot. The text never mentions them.
* The 3.2 GB is one rustc of 111 programs. The text asks for the others' peaks (v3:274). That is the measurement to make first, with question 1.

## D. The code

**`swept`.** An ordinary end cannot come: `alone` keeps its task and does not sweep without a slot (`table.rs:212-215`). A stack overflow, a fault or
an out-of-memory end in the kernel gives it back by `sync::release_task`. READ. Sound, on one condition: that
function finds a lock through the lock registry, so a registry that is off, or has no place left for the hold (32 a core), gives nothing back, and the
program is then never swept. The chooser's note (v3:162) rests on the same; one sentence should say so. The program half given back stays so: `freed` is set before
the frames go (`:228-232`), so its rest is lost, not given twice.

**The three riskiest refusals**

| place | unwind followed | result |
|---|---|---|
| `fork`, the late refusal (`proc.rs:117-119`) | `give_back`: files, loan, registers, FS, FP slot, loader, signals, frames. A refused `borrows` made no loan, and the lent tables are not marked as its own, so they stay the lender's (`space.rs:223`, `:644`) | **all back** |
| `make_info` (`table.rs:744`), in `fork` and `run_inner` | files, paths and names drop with the record; the space comes back in `Err`; FP slot and frames by the caller | **all back**; in `run_inner` the FP slot is not taken yet |
| `clone_thread` (`thread.rs:281-309`) | key, signals, registers, FS, FP slot by `refused` | kernel side **all back**. **But the new number is already in the program's memory** (`:284-289`) when four refusals can still come |

On the last: Linux, from memory, writes the parent's word only when the thread exists. A C library that reads that word to see whether a stack is in
use may then never use the stack again. Not looked up. Cure: on refusal put back what was there.

**`try-spawn.patch`.** READ. Box, stack and room in the run queue are asked before the guard page; the push looks again. `prio`, `pick_cpu`, `poke_for` and
the wake are untouched, so **the render and input tasks lose nothing they rely on**. Two things to know:
* The heap is now asked under the run queue's lock, masked, on purpose (up to four queues copied). `sched.rs:199-201` allows it and advises against it.
* The room is for the core the task starts on. **Step 1's `move_current` pushes to another core's queue** (v3:34), where nobody asked for room, and that push cannot refuse. Same for a sleeper's list. Row for step 1.

`never_ran` in it (MODEL 4): after `dismiss` the child is "gone" and in the table, and `give_back` runs outside `alone` with no second look at `freed`. A sweep
on another core gives it back first, then `never_ran` does. The frames are guarded (`space.rs:628`), but `forget_address` then clears
registers, FS and FP state by an address that may be the next program's. Masked and so not reachable on one core; before step 1: through `alone`, with the look.

## E. Sentences two programmers could still build differently

| sentence | open |
|---|---|
| "when the holder's task is no longer there" (v3:185) | who says so, by which record, and on another core |
| "has a G of at least that number" (v3:143) | which memory's G while T has two names: finding 1 |
| "written by this call once more" (v3:118) | is `lp` let go for it (it must be); what `munmap` answers when the disk is busy for 30 s (Linux has no EAGAIN there) |
| "Who waits goes on waiting while a choice is under way, beyond its 30 s" (v3:167) | is the 30 s stopped, or begun anew after it |
| "one level above the Linux tasks" (v3:167) | above the panel too, if the panel stays equal |
| "room ... divided by 3.2 GB" (v3:191) | GB or GiB; rounded down before or after the cores are compared. At 8 GB it decides between one and two |
| "a debug build stops when a call comes in with U clear" (v3:141) | an NMI or a fault inside the kernel comes in with U clear rightly |
| `move_current` (v3:34) | what happens when the other core's queue has no room |

## Limits

The builder's 160 host tests were not run by me. I read the head of `sync::release_task` and its callers, not all of it. The disk findings of section B are as
given to me; I checked `fs/diskwait.rs:23` and their two texts, not the other tree. While collecting files I asked for the **line count** of
`selfhost/MAP.md` (201), a withheld name; its contents were not opened.
