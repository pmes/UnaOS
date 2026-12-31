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

Two limits of the personality, older than all this. Past either the call answers -EAGAIN, and a build stops with it: rustc cannot start its linker, or a thread.

| limit | what one job of `cargo build` takes | jobs that fit |
|---|---|---|
| 16 programs that live (`proc::MAX_PROCS`), of which a shell and cargo are 2 | 3 at the most: rustc, the program that links for it, and the linker under that | **4** |
| 64 threads beside the first ones, over all programs (`thread::MAX_THREADS`) | 8 were the most at one time in rungs 8 to 11, cargo's own among them, one job | **8** |

So `-j 4` fits, and the programs are what bounds it. The 3 is the worst case, all jobs linking at once; it is reckoned, not run. cargo asks how many processors there are, is
told one, and runs one job unless it is told otherwise. The other bounds are nearer: all Linux programs share one core, so more jobs only fill the waits for the
disk, and one rustc of rung 11 held 3.2 GB.

**Proposal: leave both.** For `-j 8` it would be 32 programs: a constant, and with it 16 KiB more of floating-point slots, and the part of the kernel heap that the
large programs may have for pipes and folders falls from 48 to 32 MiB (`space.rs`). The table of records (64) and the books' numbers (64) would still have room.

## How to see that it works

In a Linux `sh` typed in the terminal: `sleep 100 &`, `sleep 100 &`, then print the groups from the kernel's table on the serial port (`ps` would need `/proc`): three different ones. Then fill
memory with three jobs of 110, 110 and 125 MB in an inner `sh`: one `memory full: ... ended` line, not three.
