# What each verb that starts QEMU does on a signal

BUILDWATCH changes nothing here: it signals no process. A run that is stopped leaves its QEMU as it did before, and the record says stopped
(KILL: the view says gone). Tried with a stand-in for QEMU, in `tools/aule-watch/tests/writer.rs` (`turned_off_it_is_as_if_it_were_not_there`); no verb
was run with a real QEMU.

| verb | who holds QEMU | TERM to arroyo alone (read, not run) |
|---|---|---|
| `kernel8-test` | arroyo, in the background | went on without its lock to the end of the wall, then stopped QEMU (on HUP: ended, and QEMU was left) |
| `kernel8-install` (`install-pi`) | arroyo, in the background | the same |
| `test-arm`, `test-install-ssd` (second boot) | arroyo, in the background | arroyo ended, QEMU was left |
| `x86`, `test`, `test-fat`, `test-selfhost`, `test-install`, `test-install-ssd` (first boot), `test-ptr`, `test-splash`, `test-zenbook` | the builder (`cargo run`) | arroyo ended, the builder and QEMU were left |
| `arm`, `kernel8-run` | arroyo, in the foreground | arroyo ended, QEMU was left (`kernel8-run`: arroyo waited for QEMU to end) |
| `bootleg`, `twoboot`, `battery` | an arroyo that they start | arroyo ended, the rest was left |

One trap is written differently: kernel8's lock had `trap 'k8_lock_release' EXIT INT TERM`. It is now one trap for INT and TERM with the same
content, and one for EXIT that lets the lock go and then ends the record. TERM still only drops the lock and the verb goes on, as before.

# Where a step's output goes

arroyo never stands between a step and its output.

| stdout is | the step | the record and the view |
|---|---|---|
| a terminal | runs on it | begin, end, exit code. "The output goes to the terminal where the build was started. No log is kept." |
| a regular file (`check > log 2>&1`) | writes into it | the file and its size at the step's begin and end: the live log is that part of it. At the end the run keeps its own copy, 64 MB at most |
| a pipe, or anything else | writes into it | begin, end, exit code. "The output does not go to a file. No log is kept." |

The legs of kernel-features and the gates write their own logs in every case, and these are live: the run has a second name for each.
A test verb's serial log is live too: it is made, empty, before QEMU starts, so that the run can hold it. When nothing opened it, it goes away
again before the verb looks at it, and "(no serial log produced)" is printed as before (tried with a stand-in for QEMU).
The view opens the caller's file by a link in the run's folder that carries its device and inode number: only that very file, and only
when it belongs to the owner of the folder. macOS has no /proc, so there a step in a file keeps no log (not tried).

`UNAOS_WATCH=0`: no folder, no EXIT trap. It adds one name to the environment, `ARROYO_RUN=off`, so that it also holds for an arroyo that a verb
starts after it cleared every UNAOS_ name.
