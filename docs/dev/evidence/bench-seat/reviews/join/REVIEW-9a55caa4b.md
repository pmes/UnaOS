# REVIEW 9a55caa4b (exec-join)

Delta: `056cc8ea8..9a55caa4b`. Code is 1bd7f95d5; the two commits after it are docs only.
Read by sha. Nothing was built, booted or run. Boot results are the ledger's, not mine.
Paths are under `unaos/crates/kernel/src` unless they say otherwise. `linuxabi/` is `arch/x86_64/linuxabi/`.

## Verdict

**This tip may go to the remote.** There is one new medium finding, F66: a person can keep everyone out for minutes or
longer with one large read or write. Restart on the login screen ends it and no file is exposed, so I do not hold the
push for it. It should be the next fix, because this delta is what turns a slow call into a closed machine.

| item | state |
|---|---|
| F62 program starting during Log Out | closed by reading; no run had the case (LOGOUTPAGESLEG 4) |
| F63 `fat-resolve` stack | closed: 36 KiB against a reading of 17,016 bytes. No dirty stick was mounted (DIRTYSTICKLEG) |
| F64 REMTRASH not exercised | partly: the ledger has a PASS with 17,184 of 65,536 bytes used, but the home and mixed legs were skipped (REMTRASHHOMELEG) |
| F65 boot stick on the list | closed by reading, both halves; no boot had the case |
| F60 / OPENREADBIND | closing it is right after a Log Out, apart from the narrow gap in F67 |

F62: the Log Out marks the person and then walks the table; `run_inner` registers and then asks for the mark
(`linuxabi/mod.rs:893-911`). One of the two sees the other.

## (1) Where a program can sit, and does the kill reach it

| call | what happens on a kill |
|---|---|
| pipe, socketpair, eventfd: read or write that must wait | answers RETRY; `dispatch` probes the kill on every turn (`mod.rs:639`) and holds no lock there |
| stdin, sleep and poll, wait4, epoll, flock, futex, pause, signal waits | they answer RETRY too, so the same loop. I read the returns, not each handler in full |
| waiting for its own process's lock, or a shared descriptor's | `fd::lk` yields, and a killed task is retired at the yield |
| a busy disk | `busy_park` probes the kill before each sleep and stops the wait |
| a page fault on a busy disk | the same wait, then a kill check with nothing held (`vm.rs:825`) |
| a pulled disk | the medium check or the transfer fails and the call returns the error. I did not read the USB driver's time bounds |
| **a large read or write on a disk that answers** | **no probe until the whole call is done: F66** |

There are no network sockets in this layer; the sockets are local pairs. So a true kernel hang is **not** the only thing
that can block a sign-in.

### F66 (medium): one `readv` or `writev` moves up to 1 GiB with no kill check

`iov_io` (`linuxabi/sys.rs:537`) accepts 1,024 pieces, and `do_write` takes up to 1 MiB of each. All of them may point at
the same 1 MiB of memory. The file loop (`:496`) goes on in 4 KiB steps. `diskwait::run` probes the kill only when the
disk answers busy, so on a disk that answers, nothing looks at the kill before the call returns.

- One full `writev` is 262,144 writes of 4 KiB. At 1 ms each that is over 4 minutes, at 10 ms about 44. These are sums,
  not measurements. It needs that much free space, or for `readv` a file that large.
- Up to 16 processes (`MAX_PROCS`) can each have such a call under way.
- After Log Out, writes to the person's stick are refused, which ends a `writev` there early. Reads are not refused, and
  on a UnaFS home the owner's writes still stand.
- A `writev` to the console takes the same road and needs no disk space: `console_out` prints each 1 MiB to the serial line
  (`sys.rs:392`). I did not read how fast that line takes it.
- `set_len` (`sys3.rs:237`) and the page write-back (`vm.rs:638`) have the same shape, with smaller limits.

**Fix:** probe `sched::current_kill_armed()` between pieces in `iov_io`, in the 4 KiB loop of `write_desc`, in `set_len`
and in `writeback_of`, and return the short count. Each piece is already a whole write, so stopping between two leaves the
disk no worse than a short write does. Then the 5 s bound covers everything but one disk operation.

## (2) Can a person lock everyone out on purpose

**Yes, through F66.** Anyone who can start a Linux program can start such calls and choose Log Out. Every sign-in is then
refused until the calls end or the machine is restarted. I found no way to make a call that never ends. With F66 fixed
I see no deliberate road left, only a kernel or driver hang.

## (3) What the refusal blocks

- **The administrator: yes.** The wait is in `users::login` (`fs/users.rs:902`), the same for every account. Root has no
  login at all.
- **The serial wire: only its `login` verb.** Its other lines run as the kernel and do not ask `wait_left`.
- **Restart and Shut Down: no.** Both are on the login screen (`video/login.rs:292`). The power road saves settings and
  flushes, and does not call `wait_left`. I did not read how long its flush can wait behind a running write.
- **Unlocking a locked screen: no.** It asks only for the password.

## (4) Is OPENREADBIND closed

**Yes, for the road it names.** Only the Linux layer opens files through `openobj`, and a killed process is held in `LEFT`
with its threads until each has gone. While one is there, `login` refuses. Two limits:

### F67 (low): a process whose leader has exited is not counted

`end_for` and `wait_left` look only at processes that are `is_live` (`mod.rs:1382`). After `exit_group` the process is no
longer live, while another of its threads may still be in a long read. `run_inner` adds it to `LEFT` later, in its
cleanup, about half a second after the root has ended. A sign-in that asks before then sees zero and opens.
**Fix:** count a process while `!thread::all_gone(pid)`, live or not, in both walks.

### F68 (low, older): a sign-in over an open session skips the Log Out

The shell's `login <name> <password>` calls `users::login` with no check for an open session (`users.rs:1139`), and
`session_login` accepts it. The first person is never marked as ended, so `wait_left` does not count their programs and
they run on. Their disks stay bound to them, so F60's own harm does not follow. The sentence "nobody signs in while such
a program is alive" is still not true on this road.
**Fix:** refuse `login` while a session is open, or log that session out first.

### F69 (low): the refused person is not told what to do

The form says "Could not open the session" (`login.rs:1277`), and the notice says "Linux programs ended: <n> still
closing". The shell says "refused (-EACCES)", as for a wrong password.
**Fix:** "The last session is still closing. Try again in a moment, or restart."

## Not read

The waiting handlers in full; the USB and NVMe time bounds; the fixture changes beyond the
diff; whether a real disk reaches the times in F66.
