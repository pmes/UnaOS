# What a shell needs before its jobs have groups of their own

For the builder of the terminal. The rule of who ends when memory is full (`VICTIM-RULE.md`, point 5) counts on a typed job being a process
group of its own. Today it is not. Nothing here is built.

What was run: the staged `PROBE.LNX` (BusyBox `sh`, static, glibc 2.43) on the Linux host under `strace`, on a pseudo-terminal, with the calls
answered and with them refused as UnaOS refuses them; and GNU make on the host. What was read: `sys.rs`, `proc.rs`, `table.rs`, `dev.rs`.
What is known only from memory of its source is marked (memory): bash.

## What happens today

* `setpgid`, `getpgrp`, `getpgid`, `setsid`, `getsid` are answered, and a fork inherits the group. They are not why jobs have no groups.
  `setpgid` and `setsid` follow the standard's rule since a0bf1d7dd (SR11037), see below.
* `PROBE.LNX sh` first asks `isatty(0)` and `isatty(1)`. glibc since 2.42 asks that with **TCGETS2**, which the console answers -ENOTTY, so the shell takes
  itself for a script: no prompt, no job control. Run with that refusal: 0 calls of `setpgid`; with it answered: 8 for the same three lines.
* `sh -i` goes on, finds no `/dev/tty`, tries descriptors 2, 1, 0 with `isatty`, and says `can't access tty; job control turned off`. If only `/dev/tty`
  is missing it uses descriptor 2 and has job control. So `/dev/tty` is not needed for BusyBox.
* `sh -c '...'` and a script never ask and never set a group, on Linux too. All they start stays in their group.

## Which groups there are

| typed | on UnaOS today | with the calls below |
|---|---|---|
| `sh`, in it `a &`, `b \| c`, `( d )` | all in the group of `sh` | `a`; `b` and `c` together; `( d )`: a group each |
| `sh -c`, a script | the starter's group | the same |
| `make -j` | all in the group of whoever started make (run: no call of `setpgid`) | make and all of its jobs are one group |
| `cargo build` | cargo, every rustc, build scripts, the linker: the starter's group. NOT run: the program can call `setpgid` (it is among its imports), and I have not seen it do so in a build | one group |

bash, dash and BusyBox `ash` all ask TIOCGPGRP once at their start, when job control is on (BusyBox: run; bash, dash: memory).

## The calls, on a descriptor of the console

| call | number | answer |
|---|---|---|
| TCGETS2 | ioctl 0x802C542A | as TCGETS 0x5401, but 44 bytes: 4 words of flags, `c_line`, 19 of `c_cc`, two speeds |
| TIOCGPGRP | ioctl 0x540F | writes an `int`: the group in front. Before anybody has set one: the group of the first program. See "no stop" for a caller that is not in front |
| TIOCSPGRP | ioctl 0x5410 | reads an `int`: that group is in front from now on. -EFAULT; -EINVAL below 1; -ESRCH if no process of the run, nor one that has ended and is not waited for, has it. Allowed from a group that is not in front: the shell calls it so after every job, with SIGTTOU ignored |
| TIOCGSID | ioctl 0x5429 | (memory) the session: what `getsid(0)` says. No shell here was seen to ask |
| `setpgid` 109 | | in the personality's own code, not the terminal's; in force since a0bf1d7dd: only oneself or one's own child that has not called `execve` (-EACCES after it, -ESRCH for anybody else), and only a group of one's own number or one that a process of the same session has or had until it was waited for (-EPERM). The head of a session keeps its group. `setsid` is refused (-EPERM) to a program that heads a group. Parent and child both call it, in either order |
| `wait4` 61 | | as today; `WUNTRACED` is accepted and never reports a stop |
| `kill(-group)`, `kill(0)` | | as today |

What a shell does, in this order (run): TIOCGPGRP; `getpgrp`; `setpgid(0, own pid)`; TIOCSPGRP to its own group. For each job in front: `setpgid(child,
child)` in both; the child TIOCSPGRP to its group, then `execve`; when it ends the shell TIOCSPGRP back to its own. For `a &` the same without TIOCSPGRP.

## Two traps

* **No stop.** UnaOS does not stop programs: SIGTTIN, SIGTTOU, SIGTSTP and SIGSTOP do nothing. A shell that is not in front asks TIOCGPGRP, sends
  SIGTTIN to its own group and asks again, without end (BusyBox and bash; memory). So a caller whose group is not in front, while a living
  process is in the front group, should be told -ENOTTY: the shell then goes on without job control. If nobody living is in the front group, answer the
  caller's own group: a shell that was killed must not leave the terminal to nobody.
* **`isatty` becomes true** for programs of glibc 2.42 and later. `ls` of BusyBox then prints columns and colours, and `sh` edits its line itself, letter by
  letter, unless `c_lflag` has ICANON without ECHO. As long as the console gives whole lines, ICANON is what is true.

## Keys

* Ctrl-C: SIGINT to every process of the front group, and only to it. With job control the shell is in another group and lives. Today Ctrl-C ends the
  whole run; that must stay as the way out when the front group is the first program's, or when a second Ctrl-C finds the same group still there.
* Input: only the front group reads. A `read` from another group would stop the reader on Linux; here -EIO, which Linux gives too when SIGTTIN is ignored.
* At the end of a run the front group is forgotten: pids, and so groups, begin at 1 again (the same trap as SR11033).

## How many programs and threads at once

There were two fixed limits, 16 living programs and 64 threads beside their first ones, over all. Past either the call answered -EAGAIN, and a build stopped with it. They are
lifted (SR11120, SR11121): 1,000 programs live at once, and threads until the kernel heap is low, about 5,000. One job of `cargo build` takes 3 programs at the most and 8 threads
(rungs 8 to 11), so neither bounds the jobs any more. What bounds them is the one core that all Linux programs share, and memory: one rustc of rung 11 held 3.2 GB.

**What one costs.**

| | before | now |
|---|---|---|
| a thread | 40 KB of kernel heap for its stack and guard while it lives; and for each of 96 places, used or not, 560 bytes in fixed tables | the same 40 KB, and some 1.5 KB of records, both only while it lives; its place in three lists stays for the next |
| a program | a thread's, its page tables, some 2 KB of records; 64 records at most | the same; for all together 4.9 MB once, at the first Linux program, for the books of who holds what and the room of the choice |

**Why the tables were fixed.** A set of programs was one machine word, which made the books of shared pages and the choice of who ends cheap and free of the heap. The thread
places were arrays because a page fault and the entry of a call read them with interrupts masked. A set is 1,024 bits now, and the places are lists that only grow.

**Who says no.** A new thread is refused with -EAGAIN when the kernel heap would fall under the 32 MB that are kept free; a program that has more than 64 threads is refused 64 MB
earlier, so that others can still start. A program is refused for the same reason, or as the 1,001st. Nobody ends for a refusal. Want of pages is another matter: that is the
rule of `VICTIM-RULE.md`. One program can have 4,095 threads, by the bits its keys have.

**When the kernel heap has nothing at all**, past that floor, the tables of programs, threads, signals, waits for a word, signal stacks and loaders refuse too, and the call answers
-EAGAIN or -ENOMEM (SR11131). They were trees that cannot refuse, and the kernel would have stopped. What still cannot refuse on the way of a `fork` or a thread, so that there the floor is the
only fence: the task's own stack of 40 KB and its record (`sched.rs`), and in a `fork` the copies of the descriptor list, the names, the loader's record and the process's own record.

**A share for programs (design, not built).** One program that forks without end takes all 1,000 places, and then the shell cannot start `kill`. The rule for threads, said for programs:
1. While 128 places or more are free nobody is counted, and nothing changes. A build of 200 programs never meets the rule.
2. Below that, a job that has 64 living programs or more gets no other: -EAGAIN. A smaller one does. Nobody ends.
3. A job is what the first program of the run, the shell, has started: from the asker up through the nodes that the choice of who ends keeps (`unit`, `above`: SR11028), the last one before the shell's.
4. Not the process group and not the session: a program may give each child a group or a session of its own, and each would be a small one. A node hangs under its maker's whatever it calls itself.
5. The shell's own node is no job: its forks are counted by themselves, and it can always start one while a place is free.
6. It is asked in `register`, under the table's lock, in the step that joins: two who ask at once cannot both have the last place. One pass over the table, and only when places are few.
7. The heap: a job of 64 or more leaves 64 MB, as a program with 64 threads does, by the same test at the same place.
8. Known limits: 64 + 128 places let two such jobs and a small one live; a third finds less. What runs under one `tmux` or one script is one job. `Ctrl+C` or `kill` ends it as now.
9. Tests, red first: a job forks until it is refused, then the shell starts one and ends the job; the same with `setsid` in each child, and with makers that end at once; 200 programs beside nobody.
10. Open: whether a job started by a daemon that has left the shell's tree hangs under the first program; `emptied` says so, and a test must.

**What looks at all of them**, on the host, at 1,000 programs or 1,024 threads:

| walk | when | cost |
|---|---|---|
| the sweep of ended programs (`table.rs::gc_in_turn`) | once a millisecond while any call waits; before, at each turn of each such call | 35 us |
| is an ended child there (`child`) | each turn of `wait4` | 2 us |
| who runs here, which thread am I | each call | under 0.1 us, by a map |
| a list of all programs (`snapshot`) | each of these | 0.05 us: a count, no copy. The list is made anew, 8 KB, when a program starts or goes |
| the threads of one program (`live_threads`), and its new number | each `clone` | 7 us in all |
| those who wait for a word of memory (`futex`) | each wake, and each turn of a wait | read, not measured: one array of 24 bytes for each waiter |
| is memory on its way | each turn of one who waits for a page | 18 us |
| who ends | when nobody's memory is on its way | 14 ms, interrupts masked; with a dozen programs 0.3 ms, before 0.04 |

The scheduler's own queue looks at each task of its core at each tick (`sched.rs`, read); that is not the personality's and is as it was.

**What a program is told about processors:** one (`sched_getaffinity`, `sys2.rs`), and that is so: every Linux task runs on the core of the one that made it. cargo therefore runs one
job unless it is told otherwise. This is the one place that says it.

## How to see that it works

In a Linux `sh` typed in the terminal: `sleep 100 &`, `sleep 100 &`, then print the groups from the kernel's table on the serial port (`ps` would need `/proc`): three different ones. Then fill
memory with three jobs of 110, 110 and 125 MB in an inner `sh`: one `memory full: ... ended` line, not three.
