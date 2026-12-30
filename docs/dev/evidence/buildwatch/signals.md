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

Now, for every one of them:

| signal | what happens |
|---|---|
| TERM or HUP, to arroyo alone or to its group | the run ends at once. It stops the QEMU below it, the scripts that type into it and the processes between them and it: by pid, TERM first, KILL after 3 s. The kernel8 lock is released, the record says stopped, and the status is the signal's (143, 129) |
| INT to the group (Ctrl-C) | the same, when the command that runs dies of it, as sleep, python and cargo do; the status is 130 |
| INT to arroyo's pid alone | bash waits for its command, and goes on if that did not die of the INT: the run comes to its own end and stops QEMU there. As before |
| KILL | nothing can run after it: QEMU is left. The view says gone |

A QEMU that the builder started through `sudo` belongs to root and cannot be stopped this way.

An arroyo that a script starts with `&` ignores INT from its birth (the shell's rule, as before): stop it with TERM.
