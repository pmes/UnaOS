# What each verb that starts QEMU does on a signal

Shown with a stand-in for QEMU, in `tools/aule-watch/tests/writer.rs` (`a_killed_run_stops_the_qemu_it_started_and_nothing_else`):
QEMU as a child, and QEMU below another process. No verb was run with a real QEMU.

| verb | who holds QEMU | before BUILDWATCH, TERM to arroyo alone (read, not run) |
|---|---|---|
| `kernel8-test` | arroyo, in the background | went on without its lock to the end of the wall, then stopped QEMU (on HUP: ended, and QEMU was left) |
| `kernel8-install` (`install-pi`) | arroyo, in the background | the same |
| `test-arm`, `test-install-ssd` (second boot) | arroyo, in the background | arroyo ended, QEMU was left |
| `x86`, `test`, `test-fat`, `test-selfhost`, `test-install`, `test-install-ssd` (first boot), `test-ptr`, `test-splash`, `test-zenbook` | the builder (`cargo run`) | arroyo ended, the builder and QEMU were left |
| `arm`, `kernel8-run` | arroyo, in the foreground | arroyo ended, QEMU was left (`kernel8-run`: arroyo waited for QEMU to end) |
| `bootleg`, `twoboot`, `battery` | an arroyo that they start | arroyo ended, the rest was left |

Now, for every one of them (with `UNAOS_WATCH=0`: as before):

| signal | what happens |
|---|---|
| TERM or HUP, to arroyo alone or to its group | the run ends at once. It stops the QEMU below it, the scripts that type into it and the processes between them and it: by pid, TERM first, KILL after 3 s. The kernel8 lock is released, the record says stopped, and the status is the signal's (143, 129) |
| INT to the group (Ctrl-C) | the same, when the command that runs dies of it, as sleep, python and cargo do; the status is 130 |
| INT to arroyo's pid alone | bash waits for its command, and goes on if that did not die of the INT: the run comes to its own end and stops QEMU there. As before |
| KILL | nothing can run after it: QEMU is left. The view says gone |

A QEMU that the builder started through `sudo` belongs to root and cannot be stopped this way.

An arroyo that a script starts with `&` ignores INT from its birth (the shell's rule, as before): stop it with TERM.

# How a step's output is kept (round 3)

| where the step's output goes | what happens |
|---|---|
| stdout or stderr is a terminal | the command runs on it, as without a record: no pipe, no colour setting, no log. The record gets its begin, its end and its exit code; the view says where the text is |
| neither is a terminal | the command writes into files of the run's folder. One follower (`step-copy.py`, copied into that folder when the run starts) reads them and passes the text on as it comes, stdout and stderr each on its own way |
| no room (512 MB), no python3, no folder, or `UNAOS_WATCH=0` | the command runs as without a record |

**Why files and a follower, and not a pipe.** With a pipe between them, a copier that dies takes the command with it (status 141), and no care can close that fully. A command that writes into a file cannot be reached by what the reader does.
The follower's place in the text is the position of the open file itself, which arroyo shares with it. When the step ends arroyo tells the follower to finish and waits for it; if it is dead, arroyo delivers the rest itself. So the status is the command's own and the text is whole; the part after the follower's death comes at the step's end, not live.

What is different from a run without a record, off a terminal:

- The command sees a file and not a pipe. Neither is a terminal.
- If the reader goes away (`./arroyo check | head`), the running step is not ended by it: it runs to its end, and arroyo stops at the next thing it says itself.
- A full disk: a command that cannot write its output may fail. Before each step 512 MB must be free, else it runs without a log. A step whose output is larger than what is free is not caught by this.
- A process that a step leaves behind keeps running and writing (before this round it died). What it writes after the step's end is in no place the caller sees.
- A follower killed with KILL in the instant between a piece and its mark shows that piece, 4096 bytes at most, twice.
- A command that itself opens /dev/stdout anew and empties it would empty the file. None was found in arroyo and `unaos/scripts`.
- `check_user_arch` is the one step that is a shell function. If such a function called `exit` while the follower was already dead, the rest would be in the log only. It calls none.
- After TERM, HUP or INT the follower goes on by itself until nobody can write to the files, so what the stopped command still says is shown, as before.

Every use of `$!` in the BUILDWATCH block: one, in `_step_catch`, right after an ordinary `( … ) &`. The two of a process substitution are gone, so nothing depends on bash 4.4. bash 3.2 was not at hand to run it. The other `$!` of arroyo are older than this branch, each after an ordinary `&`.

`UNAOS_WATCH=0`: no folder, no EXIT trap, no `_run_stop`, kernel8's trap as it was, and nested arroyos inherit it (zenbook, twoboot and foldleg clear the other UNAOS_ names and keep this one). `check`'s host-tests line still has the two new crates, with or without the switch: they are tests of the tree, not part of the recording.
