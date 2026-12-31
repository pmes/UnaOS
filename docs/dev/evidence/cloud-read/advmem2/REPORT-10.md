**dd47e90be: good, with two small changes.** The double free is closed at all three places, on one core and on two.
**Version 2:** step 0 with named changes; step 1 with named changes, once the owner has decided; step 2 build as written, but it changes nothing in a 6 GB guest; step 3 with named changes; step 4 not yet.

**The 41 rows:** cure named and sound 33; named, not sound as worded 5 (rows 1, 4, B-E, 8, 34); "stays" and the reason holds 3 (13, 15, B-G); "stays" and it does not hold 0.
**The 8 highs:** closed by the text 5 (double give-back, two last threads, one signal twice, FP save, two askers); closed with a change below 2 (page tables' word, the chooser); handed to the owner 1 (a key's wait).

Code at dd47e90be, files without a folder in `linuxabi/`; design at 2b549b9dc. READ = the code. PAPER = reasoned from the text. MODEL = `model10.py.txt`, `model10-output.txt`. The host tests were read, not run; nothing was booted.

## 1. Findings, ranked

**1. HIGH, READ. Section 8's standing slot would make every Linux task impossible to kill.** The slot is not only room: having one means "in a park scope", and its `keep` means "do not end me". `ParkScope::open` gives an inner scope nothing when the task has a slot (`block.rs:5676`), so nobody's `drop` clears it (`:5720`). The first `kept()` then sets `keep` for good (`:6083`), and the scheduler ends no task that has it (`sched.rs:6544`). The deadline is not reset either (`:5782`): after some 6 s all later waits for a busy disk stop at once. *Change:* split "reserved for this task" from "scope open"; opening and closing clear the second only.

**2. HIGH, READ. Section 7's test "still gives 128 MB" refuses choices that are right today.** The rule may choose less: the first program's largest copy "however small" (`VICTIM-RULE.md:29`, `choice.rs` `of_world`, first return), the largest group, a whole branch under 128 MB. With many small programs each try fails, and after the third no program can start and nobody ends. *Change:* it stands if it still gives the lesser of 128 MB and what the choice itself reckoned for it.

**3. HIGH for step 3, MODEL. The flush, as worded, lets a freed page be read, in two ways.**
* *U written by a plain store.* x86 may read the generation before that store is seen by others; the sender then sees no U and frees. My 862 states of REPORT-8 assumed that this cannot happen; the design took that over. *Change:* write U with an exchange, then read. With it: no bad state.
* *G kept over a change of memory.* G is "the generation of its last flush", but each memory counts by itself. A core comes from A (900) back to B (7): 7 is not newer than 900, so it does not flush, though it may have walked B's tables unasked after loading them. *Change:* each load of a table sets G to that memory's generation, read before the load.
* The swap of steps stays excluded: the text names the order. My missing word per core is there (T). To add: T is written before the table is loaded, and the old name goes only after.

**4. MEDIUM, PAPER. A chooser that dies leaves "a choice under way" for ever.** Askers then wait beyond their 30 s, and `forget()` waits too. A kernel stack overflow halts one task alone; the park slot does not help there. *Change:* the note holds the task's number; the place that takes back a dead task's locks clears it.

**5. MEDIUM, READ. The Log Out holds a dead program's lock and is no sweep.** `write_home` (`mod.rs:962`) takes `lp` and writes files home, with rests. If the run's end comes then, `try_lock` fails and it prints "ended holding its own lock: its memory is not given back" (`mod.rs:621`): false, and the memory is lost. It is possible today and older than this commit. *Change:* `write_home` goes through `alone` too.

**6. LOW, MODEL. The run's end throws away `None`.** `i.alone(..)` at `mod.rs:612` gives `None` when another sweep has the program. If that one meets a busy disk it goes away without giving back (`table.rs:798`), the table is cleared, and the program is on no list. *Change:* on `None`, `left_add`. With it: no bad state.

**7. LOW, READ. `swept` has no owner.** See 2.

## 2. The cures at dd47e90be

| question | answer |
|---|---|
| closed on one core, on two | Yes, both (MODEL: gc, `left_settle`, the run's end, in pairs and with a third). The old order gives back twice in each. Both halves are needed: with the mark but without the second look at `freed` it still happens |
| what makes a sweep alone | One flag, `swept`, set by exchange (`table.rs:206`); no lock, no owner |
| can it stay set for ever | Not by Ctrl-C or a kill. By a sweeper that dies in the kernel (a stack overflow): its locks are taken back, the flag is not. Also by N4 (`fd::lk` yields without a slot) until row 4 is cured. An owner's number instead of the flag cures both |
| their narrowing of my Ctrl-C finding | **They are right.** `Whole` keeps the verb's task from start to end (`mod.rs:371-395`); I had missed it. It is narrower than they say, too: a slot is refused only when every slot is in use, 64 at the least, **and** the heap gives no block (`parktab.rs`, `take`). So "the heap is empty" in rows B-F and B-E, and in my N4, is not exact |
| "does not rest" | Not quite. Giving back may free heap, the next rest then gets a slot and yields (`diskwait.rs`, `breathe`). Harmless: it is kept meanwhile |
| how long the masked stretch is | Giving back 2,173 MB: about 0.3 to 0.6 s, at the very most 1.9 s (the slower of the two rates for all of it; both contain the rests and a loaded host). **Writing changed mapped pages home is worse:** by the `writev` figure 19 ms a MB, so 500 MB would be 9 s |
| what that stalls | Everything on that core, and its tick. Every new task on any core waits 2 ms and sends it an NMI. Keys and drawing go on: that core is neither the render nor the service core |
| is a bound needed | No; remove the case. `run_path` takes the slot once and refuses to start without one; `renew` resets the clock (`park_renew`, `block.rs:6073`) instead of giving the slot back and asking anew, which on several cores another task may win |
| can the two tests fail | Yes. v14 lets a second sweep in at each lock that is asked for, and goes red on the old order. It tries gc against gc only, not `left_settle`, not the run's end. v15 goes red if the masking goes; whether a slot is had is a switch in the test, so it says nothing about the slots |
| the lock's name | Sound: only printing reads it |

## 3. Version 2, the rewritten parts

**Rows named and sound that need a word more:** 19: also scrub when `LIVE_KEY` is dropped, for `switch_out` returns early then (`fpu.rs:105`). 6 and B-C: the task's number must be known before it starts; today the spawn returns it afterwards (`thread.rs:315`), and section 2's list for the scheduler lacks this. B-D: "value first, then the key" cannot be built, since taking the key is what claims the place; "the task starts after both" can. 10: the list of double reads does not exist yet.

**The choice of who ends.** My double kill is closed: mark and look are in one hold. The time is dealt with by the higher level; with the panel raised too, both share it and take turns of 4 ms. The two lines that contradicted each other are one rule now, but see finding 2. "Nothing spinning held" is not so yet: `pick` runs wholly inside the masked lock of `ROOM` (`choice.rs`, `in_room`). The room must belong to the choice under way.
**"A copy of the books alone is not enough" is right.** Read live: `unit` `choice.rs:114` (once), `above` `:125`, `:131`, `pgid` `:143`, the loan (`answers()`) `:237`, the table count `:238`, the last two again for each question. The first list also needs `is_live`, `is_ending`, `born`, `maker`, `stands_behind` (`oom.rs`, `choose`).

**What `lp` may be held across.** In step 4 no call may keep it over a disk wait; that is said, and step 3 builds it. But the text contradicts itself: `munmap` keeps `lp` for its whole length, and it writes changed file pages home first, waiting for the disk (`vm.rs:763`). `msync` (`:1276`) and `madvise` (`:1254`) do the same; opening, `execve` and the loader are not named. Until each is listed, the program's other threads stop at their next call or fault for all of that disk time.

**The job count.** One source, so asking twice gives the same, if the number is stored at the run's start; the text does not say where. Of the places that answer, `sched_getaffinity` (`sys2.rs:118`), `getcpu` (`remap.rs:338`) and `sched_setaffinity` agree, and `/proc` and `/sys` are absent. By hand is `cargo -j`.
**The text does not say plainly that the gain is then zero in a 6 GB guest.** Section 1 reckons its gain for two and four jobs on that very guest, section 9 gives it one. Step 2 there measures one job against one. It needs room for 6.4 GB for two jobs, 12.8 for four: guests of about 8 and 15 GB. Step 1's two and four jobs by hand need them too, or somebody is ended and the stop rule ends the work.

## 4. The volume's lock (`fs/unafs.rs:926`)

* **What it waits for:** `MOUNT`, one lock for the volume, spun for with interrupts off and without a bound or an order. Only the render task has a bound (`video/renderwedge.rs:201-212`).
* **Reads: they are right.** A Linux program's read keeps it over the disk (`fs/vfs.rs:5861`: `read_data` in the hold), 256 KiB at a time (`sys.rs:1539`). The split read exists but is for paths, not for pinned files. With n cores reading, one may wait for n-1 such pieces, or more, since nobody queues.
* **Writes: too dark.** The data goes to the disk with `MOUNT` released, under a ticket (`unafs.rs:4714`). Whoever finds the ticket taken and is masked is told busy at once (`:4551-4564`) and sleeps a tick. The spin is for staging and for the root's flip. On an encrypted volume the whole commit is in the hold (`:4683`).
* **Today or step 1?** The spin exists today, against native tasks on other cores; step 1 adds Linux against Linux. It is **not** the cause of "txn restarted on Busy": that line comes from a disk that refused a sector (`:869`, `:1109`). A spin prints nothing.
* **Cheapest cure for step 1:** let the read of a pinned file plan under the hold, read outside it and check again, as the split read does.

## 5. Sentences two careful programmers could build differently

| place | open |
|---|---|
| 6 "write U; then read" / "T written at each load" | finding 3 |
| 6 "each core whose T names that memory has flushed" | flushed since the table was unhooked, or ever |
| 7.3 "gives 128 MB" | finding 2 |
| 7.4 "until one stands" | who tries again when no asker is left, and does a page's asker wait or end |
| 7.2 "the asker's `lp` is held" | in a loan the lender's too: may both be kept for seconds |
| 5 "the open file is taken out by reference" | who keeps the file's position when two threads read at once; the turn (`sys.rs:615`) or nobody |
| 4, row 23 "one atomic" | when an ask that failed is taken off again |
| 9 "room at the run's start" | before or after the first program is loaded; where the number is kept |
| 2 "computing programs on each core, once in 100 ms" | what counts as computing |

**A host test can settle before a boot:** finding 1 (a task with a standing slot, `kept()` opened and closed, then killed); finding 2 (300 programs of 1 MB); finding 4; finding 6 and `left_settle` against gc (v14 with another second); rows 1, B-A, 18, 20, 27, 32; the job count for 6, 8 and 15 GB. **Only a boot can:** the flush, the move, the FP save.

**A correction to my REPORT-9:** version 2 is right that sound is filled by whoever plays, at each write (`audio/mixer.rs:25`), and I was wrong to say that no build can then delay it.

## 6. Tried and not broken

A third sweep; `left_settle` against the run's end; a sweep let in between the mark and the lock; a loan given back twice (it is taken out once); a second `finish` (it is an exchange); an address used again after the run's end (nobody joins then); two senders of a flush waiting for each other; a `vfork` child and its lender's threads on different cores (one memory, one name); a program that moves at its `execve` leaving its old table loaded (row 11's cure covers it).
**Not checked:** the two disk drivers, what a presenter holds, the serial line, `ldso_core`, cargo and rustc. Nobody has read those yet.
