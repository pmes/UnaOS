# Review d3b865c48..6c36ddf0a (exec-linuxmem)

Paths without a folder are in `unaos/crates/kernel/src/arch/x86_64/linuxabi/`. Line numbers are at 6c36ddf0a.

## Verdict

**Into the tree that boots the self-build: YES, WITH CURES.** Cure H1 first; it is new in this range. M1 is older than the range, but sits on the same path and is a few lines.

By reading, the road cargo and rustc take (fork or `clone(VM|VFORK)`, then `execve` in the child) does not reach the new wait: the child is a process of its own, with one thread. I found no hang and no wrong refusal on that road. H1 and M1 need a program that has threads of its own and calls `execve` itself.

## HIGH

### H1. An error on a retry of `execve` goes back to a program whose other threads have been ended
This is the other reader's claim. **It is so, and 4bd71e90c brought it in.**

What happens:
1. First pass: `proc.rs:219` calls `exec_kill_others`, which asks every other thread to end (`thread.rs:503-507`). `proc.rs:220` answers RETRY.
2. `mod.rs:276-326` gives the lock back, yields, and calls `sys::handle` again with the same arguments. Nothing is kept from the first pass.
3. So each retry runs `proc.rs:153-218` whole again. Every error there is an ordinary return to the caller:

| line | step | errors |
|---|---|---|
| 153-156 | path lookup | what `resolve` gives |
| 158-165 | arguments, environment | -EFAULT, -E2BIG; a thread asked to end in ring 3 still has a slice in which it can change or unmap them |
| 172-175, 194-197 | `exec::bind` | -EAGAIN (disk busy), -ENOENT, -EACCES, -EIO (`exec.rs:63-68`) |
| 178, 198 | `no_run` | its refusals |
| 185-190, 203 | script line, loader question | -EIO, -EAGAIN, -ENOEXEC |
| 205-211 | image head | -ENOENT, -EAGAIN, -EIO, -ENOEXEC |
| 213-215 | `may_go` | -EIO |

4. `mod.rs:294` hands the error to the program. Its other threads are gone. They were ended where they stood, so a lock of the program that one of them held stays taken, and a `join` on one never returns (its clear-tid word is not written on that road).

At d3b865c48 this could not happen: the threads were asked only after the new image was loaded (old `proc.rs:258`), so every error before the reset left the program whole.

How it is met: a threaded program that replaces itself while the disk is busy, or while the file is being replaced. It gets "try again" and then hangs or goes on half dead. A build's children have one thread and pass line 219 at once, so they never retry for this reason.

The order that is right (Linux does the same; from memory of its source): everything that can fail is done BEFORE the threads are asked; asking them is the point of no return; any failure after it ends the process with a fatal signal.

Cure:
* Do lines 153-217 once and keep the result (path, arguments, environment, `pin`, `img`, `dynamic`) for the calling task. Then ask the threads. A later pass that finds it kept goes straight to line 219. The lock must still be given back in between, so waiting inside `execve` with `p` held is no cure.
* When the threads are gone, write the mapped files home once more before `p.asp.reset()`: one of them may have changed a page since. A failure there is told to the person (`Home::tell`), not returned.
* From the first ask on, no error goes back: set `killsig`, call `info.end(None)`. The same for the three returns after the reset (`proc.rs:231`, `243`, `251`), which today count on the old address being unmapped. At 251 the new image is loaded already, so that address may hold code.
* Smallest stopgap: remember on the calling thread that it has asked; an error other than RETRY then ends the process.

## MEDIUM

### M1. The futex waits of the ended threads stay, and can swallow a wake of the new program (older than the range)
A thread that `execve` ends in a futex wait leaves through `proc::killed` (`mod.rs:278`), without `cancel_wait` (`thread.rs:585`). Its record stays in `FUTEX` until the whole process is freed (`thread.rs:493`). `execve` does not remove it. The new program has the same `pml4`, and the image, mmap and brk bases are fixed, so the same address is likely. `wake(.., 1, ..)` marks the first record that fits (`thread.rs:549-557`), which is the dead one, and stops: the living waiter sleeps on.
Met by: a threaded program that replaces itself with a threaded program; a rare hang with no message.
Cure: in `execve`, once `exec_kill_others` says true, `fx(|v| v.retain(|w| w.pml4 != info.pml4))`.

### M2. No test reaches the wait
The host crate does not compile `proc.rs`, `signal.rs`, `sys.rs` or `mod.rs` (`linuxmem-host/src/arch/linuxabi.rs:6-20`, stand-ins below). f63 asks only `exec_kill_others`. The retry, the exemption in `signal.rs:279`, H1 and M1 are outside all 112 tests.
Cure: one fixture for the boot: a program with a thread in `read`, one in a futex wait, one in `nanosleep` and one spinning calls `execve`; a second one does it with a path that turns bad between two passes.

## LOW

* **L1. The wait has no bound of its own** (`proc.rs:219-221`). It ends when each thread is off its core. A thread in a disk call can hold it up to 30 s (`fs/diskwait.rs:19`). The log names it (`sys=59 execve ... -> blocks`, `mod.rs:318`). Cure: after some seconds, one line with the threads and their calls (`Tasks::say` exists).
* **L2. A thread that was asked to end can still end the whole process.** `exit_group` is taken before the kill check (`mod.rs:262-267`), and `on_exit(group)` ends everyone, the caller of `execve` too (`thread.rs:394-395`). It needs the thread's last slice. Cure: if `current_kill_armed()` and the process is not ending, treat 231 as 60.
* **L3. A thread other than the first that calls `execve` keeps its own tid.** `getpid` stays right; `gettid` is not the pid (`thread.rs:183-185`). Linux gives it the pid. A caught signal sent with `tgkill(pid, pid)` is queued for the dead first thread and never delivered (`proc.rs:379-383`). Older than the range. Cure: hand the leader's record over when the wait is done.
* **L4. A caught signal that arrives during the wait is lost** if its default would end the program: `exec_reset` sets the default (`signal.rs:458-462`) and `deliver` then drops it (`signal.rs:336-338`). Linux ends the new program. Ctrl-C and SIGKILL are not affected. Cure: act on pending signals after the reset.
* **L5. `setpgid`, order of refusals:** a child that has called `setsid` and then `execve` gets -EACCES (`table.rs:362`); Linux looks at the session first and says -EPERM. No shell depends on it.
* **L6. `setpgid` on an ended child that had called `execve`** gives -EACCES while its record is in `procs` (`table.rs:362`), and 0 once it is in `dead` (`table.rs:350-356`). Linux: -EACCES in both. `Dead` has no `execed`. Harmless to shells; the answer depends on timing.
* **L7. `getsid` of an ended, not yet awaited child** gives -ESRCH once it is in `dead` (`table.rs:388`), though `Dead` has `sid` and `getpgid` does look there (`proc.rs:395`).
* **L8. The log says `part=first` for a part of the REST that goes alone** (`oom.rs:258`, `283`), and for `by_share`. Who reads the boot's log cannot tell the second step from a first. Cure: a word of its own, `part=rest-alone`.
* **L9. "Gives enough" is measured in two ways.** `pick` counts page tables and frames of unknown holders (`choice.rs:83-87`, `148-151`); the test for "alone, once" counts known frames only (`oom.rs:257`). Near 128 MB, or when the sets have run out, the whole rest goes though the part would do. It errs to ending more.
* **L10. A tie between groups goes another way than before and than the model:** kernel by the bit mask (`choice.rs:143`), model by the group's number (`victim.rs:189`). Cure: `(back, key, g)`.

## The questions

### 1. The wait of `execve`
**On what, how long:** on `Thr::gone()` (`thread.rs:60`) of every other thread of the same `pid`: it has left, or the scheduler has dropped it (`arch/x86_64/sched.rs:284`, `6639-6641`). No bound of its own (L1).

| case | what I read |
|---|---|
| thread in a terminal read, futex wait, `nanosleep`, `poll`, `wait4` | leaves. These are retry loops, not sleeps: at its next turn `thread::begin` sees the kill (`mod.rs:278`, `thread.rs:471-474`) |
| thread that waits for the disk | is woken (`sched.rs:6744-6771`), `busy_park` answers Stop (`drivers/block.rs:5790`), it leaves; up to 30 s where the call may not stop |
| thread in its own page fault | `diskwait` and `oom::again` stop on the kill (`oom.rs:168`), then `vm.rs:928`, `934` |
| thread that computes in ring 3 | dropped at its next switch (`sched.rs:6544-6546`), one time slice |
| two threads in `execve` | no deadlock. Asking needs the process's lock. Whoever is asked never gets into a call again (`begin` gives None), so it cannot ask back |
| `exit_group` by another thread | if it comes first, the process ends: `proc.rs:216`, or the kill check at `mod.rs:290`. If it comes after the ask, L2 |
| SIGKILL, ending for memory, Ctrl-C during the wait | `info.end` asks the caller too; it leaves at `mod.rs:278`, `290` or `322`. `interrupts` = false for 59 stops only caught signals |
| another thread's fork at the same time | not half dead: `fork` runs whole under the process's lock and copies an intact old image; `register` refuses a caller that was asked (`table.rs:536`) |
| `posix_spawn`, `CLONE_VM\|CLONE_VFORK` | the child does NOT wait for the parent's threads. It is a copy-on-write fork with its own `ProcInfo`, pid and page table (`proc.rs:114-119`, `75-88`); `of_pid` goes by pid (`thread.rs:86-91`) and finds none |
| what is held while waiting | nothing: `p` is dropped at `mod.rs:289`; no table lock; `yield_now` at 325 |
| pid when another thread than the first calls it | `getpid` keeps the process's; `gettid` does not follow (L3) |

As before the range, the parent of a vfork does not wait, and does not see an error the child writes to shared memory.

### 2. `setpgid`, `setsid`
| rule | code | |
|---|---|---|
| negative pid or pgid: EINVAL | `table.rs:339` | as POSIX |
| neither oneself nor one's child: ESRCH | `358-361` | as POSIX |
| child after `execve`: EACCES | `362-364` | as POSIX; order L5, ended child L6 |
| child in another session: EPERM | `365` | as POSIX |
| target heads a session: EPERM | `365` | as POSIX |
| group not in the session: EPERM | `347-349`, `365` | as POSIX; an ended member counts until it is waited for |
| `setsid` when a group has one's number: EPERM | `376-378` | as POSIX |

**"Has called execve"** is `ProcInfo::execed`, set only in `starts` (`table.rs:566`), after the point of no return. Every fork makes a new record with `false` (`table.rs:635`). A failed `execve` does not set it.

**Shells:** a job set from both sides, in either order, works. If the child was faster and has called `execve`, the parent gets -EACCES, as on Linux; bash and ash ignore that (memory). `tcsetpgrp` and `tcgetpgrp` answer -ENOTTY before and after this range (`sys.rs:1348-1366`), so today shells turn job control off and hardly call `setpgid`.

**The first program** heads its group and session (`mod.rs:593`, `table.rs:634`). A direct `setsid` from it now gets -EPERM, where it used to succeed. Linux refuses a group's head too; `setsid(1)` and daemons fork first. A terminal emulator's child, forked, is no head and succeeds.

### 3. The marks under the table's lock (D)
Order read: `REST` > `TABLE` > a process's `tasks`; and `REST` > the books' lock, `TABLE` > the books' lock (`table.rs:545`). I found no inversion: `gave_back` touches only an atomic (`oom.rs:109`), `forget` is called outside `table` (`table.rs:440-445`, `612-614`), nothing under `tasks` takes `TABLE` (`table.rs:153-170`), and `holders.rs` takes neither `TABLE` nor `REST`.
Every hold of `TABLE` goes through `table()`, which masks interrupts (`table.rs:240`). `mark_all` allocates nothing and prints nothing; the switches are thrown later, in `go`, outside both locks. `register` and `gc` do ask the heap under `TABLE` (`table.rs:537`, `698`), as before; I did not follow the kernel heap's growth. The loop at `table.rs:558` ends, since each pass marks one that was not ending.

### 4. "Once" (R)
**Kept** in `Rest::spared` (`oom.rs:86`), one number for the whole run. **Cleared** by a new run or the end of one (`oom.rs:101`) and by every choice that is not such a sparing (`oom.rs:261`). When nobody is left to choose from it stays, but the empty rest makes the next choice clear it.

**A program that restarts its helpers for ever** ends at the third shortage if each comes within 60 s of the last. It never ends if they are further apart (`oom.rs:240`), or if somebody else is chosen in between: two such programs that take turns as the largest clear each other's memory. Both were so before R (SR11034); R adds one round.

**The first part's choice** is not changed by R. SR11039 changes who is next, not who is first. Only a tie differs (L10).

### 5. Kernel and model
The host tests compile the kernel's own `table.rs`, `oom.rs`, `choice.rs`, `thread.rs`, `memcard.rs`. So `setpgid`, `mark_all`, "once" and the 128 MB record are tested as kernel text. The differences:
1. `execve`, the dispatch loop and `signal::interrupts` are not compiled (M2). `proc::clone` is a stand-in that answers -38.
2. The model has no "once", no 60 s and no new choice at the second step: it returns what is left (`victim.rs:160-162`). `same_as_the_kernels` compares single calls of `pick`, not `oom.rs`. "Once" is covered by f55, f56 and `victims_two_shortages`; the last prints its figures and checks only that somebody was chosen.
3. Ties between groups (L10).
4. The first program's own size: the kernel counts what it shares with its copies (`choice.rs:158-159`), the model does not (`victim.rs:193`). Older than the range.
5. The host has one core, its `request` wakes nobody, and a task that was asked is gone after one tick (`arch/sched.rs:18-28`). Slow leaving and lock contention cannot show.

### 6. Texts
* `VICTIM-RULE.md` describes the code in points 3 to 7 and in the paragraph on the locks. Not said: that the count starts anew when somebody else is chosen, L8, and L9.
* `JOBCONTROL-NEED.md:13` and `:39` say `setpgid` is in force. That is true, and the rule is given as the code has it.
* `holders.rs:159` still says the rule is not decided. Stale.
* LEDGER SR11042 says that `execve` was only read. It does not name H1.

### 7. Guarded files
None touched. The 16 changed files hold no path with `player.rs`, `keymap.rs`, `una-abi`, `drivers/xhci/mod.rs`, `quartzite`, `bandy` or `video/text.rs`.

## What I only read
All of it. Nothing was built, run or booted, and I did not repeat the 105 green and 7 red. Statements about Linux, bash and ash are from memory of their sources.

## Open points
* **Limits for the self-build, older than the range:** 64 threads besides the first ones over all programs (`thread.rs:33`, `261`) and 16 live programs (`proc.rs:18`, `table.rs:290`). Past either, the answer is -EAGAIN. "Hundreds of threads" at one time would be refused; choose cargo's `-j` by that.
* That Linux tasks stay on one core is taken from the comments (`thread.rs:7`, `mod.rs:623`). I did not follow the scheduler's stealing. The wait itself does not depend on it; the books do.
* Whether the kernel heap can come back into the choice while it grows under `TABLE` (question 3).
