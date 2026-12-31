# Seventh read: `exec-linuxmem` at `83afb5a1f`

**(7) Nothing here should stop a boot that runs a real build.** V1, V2, E1, E2 and both limits are closed. What is left matters only with hundreds of programs, or after two rare deaths in one run (W1).

RUN = twelve of their files, unchanged (choice, holders, oom, table, thread, loan, replace, proc, signal, who, slots, callloop), over my stand-ins (`built7-test.rs.txt`, `built7-output.txt`). My machine is not theirs: read the growth, not the figures. READ = their text. PAPER = reckoned. Not readable for me: `allocator.rs`, `diskwait.rs`, `usermem.rs`.

## 1. The tables that grow
- **Yes, growth allocates under the lock with interrupts masked; no, it cannot reach the chooser** (READ). `register` builds a new list and a tree node under the process table's lock; the thread, signal and futex tables do the same under theirs. The chooser is asked from four places only (`cow.rs:239`, `space.rs:510`, `vm.rs:587`, `vm.rs:924`), all for a program's page or page table. The kernel heap is a separate store that never calls it. My locks panic when one is taken twice: none did in any scene (RUN).
- What an empty heap would do: the lists use `try_reserve` and refuse. The tree nodes and small boxes cannot refuse, so there it would be a kernel panic. The 32 MiB floor asked before each fork, thread and `execve` (`sys.rs:1302`) stands in front; one program costs about 50 KiB. Sound as long as the floor stays.
- **Nothing moves under a reader** (READ). A list somebody holds is never changed: a change makes a new one. Records are counted, places in `slots.rs` are never freed. The chooser's bits are places in the list it holds.
- **At 1,000** the next fork gets EAGAIN, at 4,095 extra threads the next `clone` too (RUN). 24 more records are for those still giving memory back; when these are full a fork waits. Every old "table full" caller is still right. Two answers are dropped, `fs_tab_set` in `fork` (`proc.rs:101`) and `fpu::first` for the root (`mod.rs`): behind the floor, harmless.

## 2. What the walks cost (RUN, microseconds)

| masked | grows with | 12 | 100 | 1,000 |
|---|---|---|---|---|
| chooser, all in one group | programs x sets | 181 | 1,290 | 12,700 |
| chooser, each its own group | the same, and groups x programs | 181 | 1,980 | 27,800 |
| chooser, each started by the one before | the same, and depth squared | 176 | 1,480 | 33,400 |
| chooser, own groups, and 4,000 pairs that share a page (66 at 12) | | 182 | 4,280 | **71,800** |
| `all_coming`, each time a page is refused | sets | 6 | 6 to 14 | 9 to 23 |
| `gc`, once a millisecond for all together | programs | 0.2 | 1.5 | 15 |
| `child`, each turn of each `wait4` | programs + unreaped dead | 0.03 | 0.2 | 2.6 |
| who runs (`cur_info`), every call and fault | logarithm | 0.03 | 0.03 | 0.04 |

- **Their 14 ms is the kindest shape.** I get 12.7 for it, so our machines are alike, and 28 to 72 ms for three others. The masked part is also more than the choice: marks and the record make a whole step 20 instead of 12.7, and 40 instead of 33. A script that calls itself until it is refused has the third shape. Whoever bounds or unmasks it should measure the fourth.
- At 12 programs 45 became 181: their "0.04 to 0.3 ms" holds.
- **The worst that is not the chooser is a round of waiters, squared.** No single walk is long, but every waiting task looks again at each turn. One round of 1,000 programs in `wait4` is 2.1 ms (12: 1 us); of 4,000 threads on futexes 3.0 ms (100: 11 us), since each scans the whole futex list. A running program gets 4 ms between two rounds, so at that size a third or more of the machine goes to looking (PAPER). The cure would be waiters that sleep.
- On **every call**: `cur_info`, the thread's record, the signal look, all logarithmic. At each **switch**: a hash look-up. On a timer tick: nothing. `gc` left the per-turn path. Signals, `find` and join are no longer walks.
- **A default build (about 6 programs, 8 threads): nothing slower that a person would notice.** Every-call costs are equal or lower than before, fork and exit of a 60 MB program is not slower, the chooser's 0.2 ms comes only when memory is short.

## 3. Threads
- Per thread on the kernel heap: 40 KiB stack with guard, some 600 bytes of FP state, small records; reckoned as 44 KiB. "About 5,000" depends on the heap's size, which I cannot read.
- When the heap cannot give one more: EAGAIN, never the chooser (RUN).
- **One program cannot take them all** (RUN): past 64 it must leave 64 MiB. With exactly that left, one with 80 threads was refused and one with none got its thread.
- **Programs have no such rule** (RUN): one that forks without end takes all 1,000, then the shell's fork gets EAGAIN. As on Linux without a limit; Ctrl+C still ends the run.

## 4. V1, V2, the leak
- **V1 closed** (RUN): maker of 900 killed, child in its memory, an editor of 300 beside. 1 s and 40 s later the child alone ends, and nobody more while it leaves.
- **V2 closed** (RUN): a child that dies holding its own lock gives the loan back at the next sweep; the maker goes on; when the maker ends its memory comes back.
- **The leak they found is cured** (RUN): while a call waits, the record has no count from the waiting task.
- **The uncured remainder** (READ). A task ended after more than 30 s of waiting for a lock leaves its counts on a dead stack: some hundred bytes to a few KiB of heap, no pid, no books. The borrower of V2 leaves more, until the run ends: a record of the 1,024, a space number, one page. It holds no pid (RUN) and is not in the live count (RUN). How often in a day of builds: it takes a lock held for 30 s, which is a disk that does not answer, and a kill just then. On a healthy disk I expect none (PAPER).
- **W1, small, not new** (RUN): two such borrowers that *the memory rule* had ended, at two times, count for ever as "two choices that came to nothing" (`oom.rs`, `over`). From then on whoever asks for a page ends: my shell of 2 ended and the hog of 700 stayed. After two plain kills it is right. Cure: when `gc` takes the loan back from one whose lock is lost, clear its `oom` or its table count.

## 5. E1 and E2
- **127 is right** (RUN): the maker is told the start succeeded, then sees status 127. Shell, make and cargo treat that as on Linux; cargo shows the reason, since it reads the child's descriptor 2.
- **With no descriptor 2** only the log has the reason (RUN), and also when it is a full pipe or a file another is writing just then (READ). Linux loses it too.
- An image that does not fit is refused with ENOEXEC while the old program lives (RUN). A failed stack or image still ends by SIGSEGV, as on Linux.
- **E2** (RUN): `execve pid=2 waits in_ms=11000: | child 6 runs its own code`.
- `execve` by a second thread (RUN): `gettid` is the pid, and the new program can make a thread and fork.

## 6. The cases
My 22: 1 wrong, 3 innocents with groups; 2 and 6 without. Theirs as I modelled them (27): 0 and 0. **All 90 cases, with and without groups: every line equal to the sixth read's.** "Every cell unchanged" holds for what I can run. Their host's 140 and six I have not run.

I changed no file of theirs and none outside this folder.
