# Review of dcdee8f16 (exec-buildwatch, round 4)

Delta 13b557034..dcdee8f16, and `unaos/arroyo` against c8dbf26a0. Read by sha. `arroyo:N` and `step-copy.py:N` are lines at dcdee8f16.
"Toy" = the writer block cut out of that arroyo, with that step-copy.py, in `r4/` here (bash 5.3.9, Linux, btrfs), beside the same script with `UNAOS_WATCH=0` ("base"). All else is by reading.

## Verdict

- **Push the branch: yes.**
- **Into the trunk every developer builds with: not as it stands. Yes, once case (3), the pipe, is taken out.** Terminal and file are sound. All findings that touch a build are in the pipe. Curing W36 alone is the second choice.

## Findings

| # | severity | where | finding |
|---|---|---|---|
| W36 | **medium** | step-copy.py:52-84; arroyo:15420, 15494 | reader gone: a child that ignores PIPE lives on when the step above it dies first |
| W37 | low to medium | step-copy.py:31-36; arroyo:15512 | a paused reader no longer holds the step back: its text goes to the disk without a limit |
| W38 | low | step-copy.py:60-65; arroyo:15512 | caller that ignores PIPE: a step that failed on the base passes |
| W39 | low | step-copy.py:121, 194-202 | 64 MB stay reserved in the run's folder after a reader went away |
| W40 | low | step-copy.py:71-79, 188 | one test stands between "arroyo is gone" and signalling every process |

### W36. The grandchild that ignores PIPE (toy)
A Python child printing every 0.3 s for 6 s, `2>&1 | head -2`:

| the step is | base: child | dcdee8f16: child |
|---|---|---|
| the program itself | ends at its next line | ends after about 1.2 s (TERM) |
| a bash script that starts it | ends at its next line | **runs to its end** |
| a function of arroyo that starts it | ends at its next line | **runs to its end** |

- Why: PIPE ends the script, or arroyo itself, at once. arroyo sends USR1, `step_ended` is true, and `stop_step` returns (step-copy.py:83) before the second in which TERM would come. The child now writes to a file, so no write ever fails. On the base its next write would have ended it.
- Python and Rust programs, cargo among them, ignore PIPE. The function steps of `check` are `user-x86_64` and `user-aarch64`, its long cargo loops.
- Mostly cargo ends there too: its rustc gets the PIPE, dies, and cargo gives up. It does not when no rustc runs at that moment. Case, by reading: another build holds the lock, cargo prints "Blocking waiting for file lock", that line meets the dead pipe, arroyo dies. cargo waits on, then takes the lock and checks that crate for nobody.
- The builder's cargo figure (step.txt) is for a cargo that is not below a function, as far as the file says. writer.rs `long` is bash, which does not ignore PIPE. So no test has this case.
- **Cure, if the pipe stays:** go on until the processes below are gone, with TERM after the second, also when the step has ended; leave arroyo itself out from then on, as it waits for the follower. Toy (`r4/cure.py`): the child ends after 1.2 s in all three forms. But with a function arroyo then took 6.8 s to end, so that toy is not the final form.

### W37. A paused reader (toy)
`check | less`, nobody scrolling: on the base the step waits. Now it runs on, and all it prints goes into the run's folder: 300 MB printed, 300 MB on disk while the reader slept. A step that prints without end fills the disk. `_run_tidy` looks only when the next run starts. A normal step prints a few MB, so it is no daily matter.
This is also the easy way into the rest of W28, below.

### W38. The caller ignores PIPE (toy)
A Python step: base 120, now 0. arroyo's own next line fails in both, so the whole run was 1 in both. Harmless in practice, but signals.md says "as before", and it is not.

### W39. The room is not given back (toy)
After `| head -2`: `a.log` holds 26 bytes and takes 65,536 KB. `give_back` is reached only on the good way out. Each such run costs 64 MB until `_run_tidy` removes it, 20 runs later or at 2 GB.

### W40. Parent 0
After arroyo has gone, `main` sets `parent = 0`; a broken pipe then calls `stop_step(0, …)`. Below pid 0 is every process of the machine. Line 73 returns first, as 0 is not in the list of processes. A dry run with `os.kill` replaced: 0 processes would be signalled, for both values of `in_shell`. It is safe today by that one line. Put `if parent < 2: return` at the top.

## 1. W27 to W35

| # | now | where |
|---|---|---|
| W27 | closed for a step that is a program, open for its children in the case of W36 | step-copy.py:52-84, 166 |
| W28 | closed but for the documented rest (section 3) | arroyo:15480; step-copy.py:87-118 |
| W29 | closed: a piece of each in turn, look every 0.01 to 0.05 s | step-copy.py:155, 182 |
| W30 | closed (toy, one pipe and two: late lines arrive, arroyo does not wait) | step-copy.py:183-189 |
| W31 | closed by reading: a session of its own. KILL not tried | step-copy.py:133 |
| W32 | documented only; does not concern terminal and file | signals.md |
| W33 | closed: `tty=1` only when both are terminals | arroyo `_run_one`, `_step_run` |
| W34 | closed: figures in step.txt | |
| W35 | closed: the five sentences are changed | words.rs |

## 2. A regular file

- **No interposition.** `_step_run` runs `"$@"` with no redirection. Toy: `> F 2>&1`, `>> F 2>&1`, `> F 2> G`, `2>&1 > F | cat`: same bytes and status as the base, also when a step opens /dev/stderr anew.
- **The path** comes from `readlink /proc/<pid>/fd/N` and is taken only if it names the same file (`_run_file`, arroyo:15357). Offsets are the file's size at begin and end, not a position. The caller's file is only read, never written, moved or removed; what is removed is the link in the run's folder.
- **macOS:** no /proc, so no link, and the step runs bare. For a pipe `fallocate` is missing, so bare too. "No logs" is a matter of the view only. Not tried there. The legs of kernel-features and the gates keep theirs.
- **Several writers, or no O_APPEND:** the build is as on the base. A step's part may then show a neighbour's lines. View only.
- **Removed, renamed, emptied in mid step (toy):** the status stays the step's own (3). Removed or renamed: no end offset, no copy, and the view says "The log is not there any more." Emptied and shorter than the step's start: the same sentence (view.rs `OneLog::stat`). Emptied and grown past it again: the view may begin in the middle of a line.
- **What the view opens:** only the name `output.<device>-<inode>.log`, and only if the opened file is regular, has those very numbers and belongs to the folder's owner (reader.rs `open`). A FIFO does not block (O_NONBLOCK) and is refused, as is /dev/zero. Reads: a window of 256 KB, 4 MB a turn, 4,096 characters a line (log.rs). Lines go through `clean`, which takes out control characters.

## 3. A pipe

- **Compared with the base:** there only a process that writes dies; silent ones live. Now silent ones below the step are signalled too. That is stricter, and harmless: the run is over. The gap is the other way round, W36.
- **0.15 s against 1.12 s:** harmless. cargo's rustc is stopped as by Ctrl-C, which cargo copes with.
- **Status:** `./arroyo check | head` can now give 141 where the base gave the step's 1 (toy). Nobody is left to read it but `pipefail`, and both are red.
- **The rest of W28 (toy, disk of 150 MB, full):** 3,000 lines: all arrive, 0. 90 MB at once: 64 MB arrive, **status 1**; base 94,371,846 bytes, 0. It needs a full disk and a step more than 64 MB ahead. In the one whole `check` on file all of stdout was 92,009 lines, so no step comes near. Acceptable as a written limit.

## 4. Two pipes
Look period 0.01 s while text comes, 0.05 s at rest. Toy, a pair each 0.1 s: the same order as the base. Pairs closer than that can change places. Nobody watching two tails would see it. It is timing between two independent streams, not a change of either.

## 5. Cost
Per line, nothing to speak of: 1,000,000 lines 0.18 s against 0.04 s; 100 MB 0.38 s against 0.25 s; same checksum. Per step 0.07 s (the builder's figure).

## 6. `UNAOS_WATCH=0`
By reading, all of the delta in arroyo is inside functions reached only after `_run_open` made a folder. It returns at arroyo:15309 before any trap or folder; `_step_run` is then `"$@"`. Nothing new outside the block.

## 7. Judgment
Ship without case (3): pipes run bare like terminals, and the record holds begin, end and code. Every fault that touched a build in four rounds came from the capture, and this round still has W36 to W40 there, while terminal and file need no trust because nothing stands between. The loss is small: `check > log 2>&1` has its live log, and the legs of kernel-features and the gates keep theirs even under a pipe.

What goes: `_step_catch`, `_step_rest`, `_step_copied`, their call in `_run_exit`, and step-copy.py (202 lines). Take care: `_RUN_LOGS`, which `_step_log` asks for, is set by `step-copy.py --try` (arroyo:15344) and needs another source. The view then says "This step keeps no log."; add how to get one: `./arroyo check > log 2>&1`. Keep the code on a branch of its own for later, with W36 as its first test.

## 8. Guarded files
`git diff --name-only c8dbf26a0 dcdee8f16` names none of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, and nothing under `unaos/crates`. No `unsafe` in the code. Cargo.lock gains only `aule-watch` and `aule_core`, with no other dependency.

## Not read, not tried
- No cargo, no arroyo, no QEMU. gates-r4.txt says `gates` and `check` were not run whole at this commit; the one whole `check` was at af4fe7c3f, rc=1.
- Test results are the builder's. macOS, bash 3.2, a network disk, KILL of the whole group, two runs into one file: not tried.
- cargo's conduct while it waits for its lock is by reading of the code around it, not of cargo.
- My toys are in `r4/`; none of their processes was left running.
