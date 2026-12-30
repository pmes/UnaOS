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

# How a step's output is kept

arroyo stands between a step and its output in one case only: a pipe.

| where stdout goes | what happens |
|---|---|
| a terminal | the command runs on it, no log. The record gets begin, end and exit code; when stderr is a terminal too, the view says where the text was |
| a regular file (`check > log 2>&1`) | the command writes into it as without a record. The record holds the file's path and the size at each step's begin and end; the live log is that part of that file. stderr in another file: both are noted, and `l` changes between them. At the end the run keeps its own copy, 64 MB at most |
| a pipe or a socket | the command writes into files of the run's folder, and one follower (`step-copy.py`, copied there when the run starts) passes the text on. A stderr that is no pipe is left alone; so is a stdout that is none when only stderr is a pipe |
| anything else, no python3, no `fallocate`, no room, no folder, `UNAOS_WATCH=0` | the command runs as without a record |

The view opens the caller's file by a link in the run's folder that carries its device and inode number: only that very file, and only when it belongs to the owner of the folder.

**Why files and a follower for a pipe, and not a pipe.** With a pipe between them, a copier that dies takes the command with it (status 141). A command that writes into a file cannot be reached by what the reader does.
The follower's place in the text is the position of the open file itself, which arroyo shares with it. If the follower is dead when the step ends, arroyo delivers the rest itself, late but whole.

For a pipe:

- **The reader goes away** (`check | head`): the follower sends PIPE to the processes below arroyo, and TERM a second later to what ignores PIPE. Not to the process group: that is the caller's too. A step that is a function of arroyo (`user-*`) ends arroyo itself, as before. A caller that ignores PIPE keeps the step running, as before. With a real cargo step, `2>&1 | head -5`: see step.txt; without a record cargo ends at the next line it prints, with one it ends sooner, the status is the same (101), and its lock is free.
- **The disk fills**: 64 MB are reserved for each stream before the step begins, or it runs without a log. The follower keeps that much reserved ahead; on a full disk it takes the room of the log's own beginning, which is delivered already, so that log then begins with nothing. Tried by hand with 130 MB of text on a full disk of 150 MB: a step that prints 1 MB in 5 ms got all of it through; one that printed as fast as it could, further ahead of the follower than the 64 MB, met the full disk and failed.
- **Two pipes**: each in its own order. The order between them is not kept. Without a record nothing promises it either, but a caller that reads both as they arrive did see it nearly right; now it sees them a piece of each in turn, up to 0.05 s late. The same pipe or file for both is one stream in the order written.
- **What a step leaves behind** is heard as long as it writes, as before, and arroyo does not wait for it.
- **KILL to the whole group**: the follower has a session of its own and shows the last lines.
- A follower killed with KILL in the instant between a piece and its mark shows that piece, 4096 bytes at most, twice.
- A command that opens /dev/stdout or /dev/stderr anew without appending (`echo x > /dev/stderr`) writes over text there, where a pipe would keep it. With a file as the caller's target that was always so. None was found in arroyo and `unaos/scripts`; tools outside the tree were not searched.
- If a step that is a function calls `exit` while the follower is already dead, the rest is in the log only. `check_user_arch`, the one such step, calls none.
- **Time**: see step.txt.

Every use of `$!` in the BUILDWATCH block: one, in `_step_catch`, right after an ordinary `( … ) &`; nothing depends on bash 4.4. bash 3.2 was not at hand. macOS has no `fallocate` and no /proc: there a step in a pipe or a file runs without a log.

`UNAOS_WATCH=0`: no folder, no EXIT trap, no `_run_stop`, kernel8's trap as it was, and nested arroyos inherit it (zenbook, twoboot and foldleg clear the other UNAOS_ names and keep this one). `check`'s host-tests line still has the two new crates, with or without the switch: they are tests of the tree, not part of the recording.
