# Sixth read: `exec-linuxmem` at 92e049f1c

**(5) I found nothing that should stop a boot that runs a real build.** Leave `-j` alone, or at 3 or less with a `cc` linker (part 3). V1 and
V2 below should be cured before `vfork` is relied on; both need something unusual, which a build does not do as far as I can see.

RUN = nine of their files, unchanged and together, over my stand-ins: `choice, holders, oom, table, thread, loan, replace, proc, signal`
(`built6-test.rs.txt`, `built6-output.txt`; `v1` to `v14` are its scenes). The call loop, page tables, page faults, the program loaders and the
scheduler are READ only. My stand-in for shared memory shows who holds what, not that ring 3 sees it. Nothing ran in time.

## 1. `vfork`

| pressed | answer | |
|---|---|---|
| the start, and its failure | the maker's thread waits; the child's `execve` lets it go. -ENOENT leaves the loan out, the maker reads the error in its memory, and goes on after `_exit` | RUN v1, v2 |
| maker killed, or `exit_group` by another thread of it | the maker ends, the child runs on, as on Linux. The memory stays until the child has let go | RUN v4, v10 |
| the memory rule | the maker stands for both, its memory is counted once, both are marked in one step. That is right for cargo: the child alone gives nothing back. Before its `execve` the child is in no swarm and is no copy; after it, it is a node of its own | RUN v5, v6; swarm READ |
| a signal to the held maker | waits; its handler runs after the child has let go, so not on a stack in use. A fatal one ends the maker at once | RUN v11, v4 |
| the child writes the maker's stack and returns from the function | the kernel owes only this: the maker comes back at its own address with its own registers, for these lie on its kernel stack. What lies in memory is spoiled, as on Linux | READ |
| the child forks / vforks | a true copy / one more borrower of the same first maker; each holds its own maker | RUN v8 |
| the maker's other threads | they run on. `fork`, `mmap` and `munmap` work on the maker's one record under its lock. `execve` ends the held thread and waits until the loan is back (Linux does not wait there) | RUN v9 for `execve`; the rest READ |
| two `vfork` at once | two loans; each thread waits for its own child | RUN v9 |
| a child that never lets go | the maker's thread is held without bound, as on Linux; a kill or Ctrl+C ends it | READ |
| given back where | in `give_loan_back` alone, called from `execve` (`replace.rs:91`) and from the sweep (`table.rs`, `give_back`), under the child's lock. It *takes* the loan, so twice is impossible | READ |

* **V1. An innocent program can end beside a pair whose maker was killed.** The maker of 900 was killed, its child runs on in the memory, and a page is
  lacking more than 31 s later. The child is chosen, rightly; but whoever asks before it has left gets **an editor of 300 ended too**. `all_coming` takes
  the maker's time as over, and looks at the child's own empty books. At 1 s it is right. RUN v7. Cure: count an ending borrower by `answers()`, not `books`.
* **V2. A loan can be given back never.** `loan::with` waits for the maker's lock with the child's own lock held. `fd::lk` keeps a task from
  being ended for 30 s only (`fd.rs:247`). If the maker's lock is held longer than that and the child is killed then, it dies with its own lock. The sweep only *tries*
  that lock, so the memory never comes back and the held thread waits until it is killed itself. READ. Cure: when no task of the child is
  left, give the loan back without its lock.
* Small: while the child's call waits for the disk, the maker's other threads that touch a new page spin instead of sleeping, for the waiting
  clock they look at is not the one that runs (`vm.rs:958`, `mod.rs:233`). READ.
* Rust starts a program with `posix_spawn` only when nothing is to be done between; cargo hands on its job tokens with such a step, so its
  compilers probably still come by `fork`, and the linkers by `vfork`. Both ways must be seen in the boot. PAPER.

## 2. The point of no return of `execve`

| step | place | if it fails |
|---|---|---|
| path, arguments, file, rights, script line, kind, head of the image, changed pages home | **before**: `proc.rs:166-229` | errno, nothing changed |
| low kernel heap; the program is ending | **before**: `sys.rs:1302`; `proc.rs:230` | errno |
| *the others are asked to end* | `replace.rs:70` | |
| changed pages home once more, after a wait | after: `replace.rs:88` | **the program is not ended**; the person is told, the pages are lost. Right: nobody else is left to tell |
| the segments, or the loader with **every library** | after: `replace.rs:95-97` | the process ends |
| arguments onto the new stack | after: `replace.rs:101-103` | the process ends |

* So "everything that can fail is done before" is **not quite so**: reading and mapping the program comes after, as on Linux. READ; RUN v3.
* The parent is told SIGSEGV (status 0xb), and a `vfork` maker has been told before that the start succeeded. RUN v3. A missing library thus shows as a crash, its reason
  only in the log, where Linux has a sentence and 127. Say it in the terminal: cargo will say no more than "signal 11".
* **The kept signal: closed.** Handlers are reset, so a caught SIGTERM ends the new program at once, by 15. RUN v12. Blocked, it stays pending; one that is
  harmless by default is dropped. READ.
* **Futex records: closed.** They are dropped by process number. A live waiter of another process that shares the memory keeps its own, and
  the pair wake each other. RUN v13.
* **The unbounded wait: the reason is sound for threads, and leaves one case out.** It says that all it waits for has bounds. A borrowing child has none
  (`info.lends()`, `replace.rs:70`). Then the line every 10 s speaks of "other threads" and does not name that child (RUN v9). It is in the serial
  log only; what a person can do is Ctrl+C. Name the child in the line.

## 3. The two limits against a build

* **16 live programs**, the first counted, ended ones not: `table.rs:302, 561`. The next `fork` or `vfork` gets -EAGAIN. RUN v14. cargo then fails with "could not execute
  process"; `gcc` tries again a few times, then fails; no hang, no kill. PAPER.
* **64 extra threads**, of all programs together: `thread.rs:261`. The next gets -EAGAIN. RUN v14. In rustc that is a panic, reported as a compiler error. PAPER.
* **The number of cores does not matter.** `sched_getaffinity` answers one processor (`sys2.rs:119-124`, READ). By that cargo's default is **one job**,
  and code generation needs a job token for each unit at work, so 16 units are not 16 threads. PAPER. At one job I reckon 6 programs (shell, cargo, rustc,
  `cc`, `collect2`, `ld`) and about 8 threads: neither limit is near.

| only with `-j N` by hand (PAPER) | programs | first refused |
|---|---|---|
| all N link at once through `cc` (`cargo test`, many programs) | 2 + 4N | **N = 4** |
| all N link at once with `lld` called directly | 2 + 2N | N = 8 |
| all N in build scripts that run a C compiler (script, `cc`, `cc1`) | 2 + 3N | N = 5 |
| threads, by their own figure of 16 at two jobs (`thread.rs:31`) | 8N | about N = 9 |

**The programs bite first.** All run on one core, so more jobs gain little anyway. A `make -j` in a build script without cargo's tokens is the one road there by default.

## 4. Earlier points

* **3, the minute:** closed; text and code are one (READ; the sequence every 50 s, RUN). **4, `setpgid`/`setsid`:** still right; the answers for a child that has ended
  now follow the same order as for a live one (READ). **5, probes:** the text says what I ruled; that b03 is green I cannot see. **6, the three
  faults of `execve`:** closed, as in part 2 (RUN). Open and said: `gettid` after a second thread's `execve`.
* **My 22: 1/3 with groups, 2/6 without. 27 of their 28: 0/0 both ways.** Every one of the 90 cases ends the same programs in the same order as at
  6c36ddf0a; only the log's word is new ("rest-alone"). RUN.
