# Review of 23a523b11 (exec-buildwatch, round 2)

Delta ab0ce463d..23a523b11, and `unaos/arroyo` against c8dbf26a0. Read by sha. `arroyo:N` is a line at 23a523b11.
"Toy" = the writer block cut out of that arroyo with that `step-copy.py`, run in `r2/toy/` here (bash 5.3.9, Linux), beside the same script with no block ("bare"). All else is by reading.

## Verdict

- **Push the branch: yes.**
- **Into the trunk: not yet.** W16 and W17 change what a build shows and what it returns. Both have small cures. W18, W19 and W20 should go in the same round.
- Off a terminal (agents, CI, a file) the writer did well: bytes, streams, order and status were as without it in every toy but W17 and W22.

## Findings

| # | severity | where | finding |
|---|---|---|---|
| W16 | **high** | arroyo:15439 `_step_run` | on a terminal a step no longer has a terminal |
| W17 | **high** | arroyo:15439, step-copy.py | when the copier is missing or dies, a good step turns red |
| W18 | medium | arroyo 15409 `_run_boot_log`, 15390 `_run_exit`; model.rs:277 | `battery` and other one-step verbs can read "passed" with things not run |
| W19 | medium | arroyo:15301 `_run_open` | there is no switch to turn the recording off |
| W20 | medium | aule_core tests.rs, tools/aule-watch/tests/writer.rs | the new tests can turn everybody's `check` red on a busy or full machine |
| W21 | medium | arroyo:15448, `$!` | on macOS's bash 3.2 the wait for the copiers may not work, or may signal an old pid |
| W22 | low | step-copy.py:22 `LEFT_BEHIND` | a process a step leaves behind is killed when it next writes |
| W23 | low | clean.rs:26 | a hostile log line can still hold up the view |
| W24 | low | clean.rs:11 | some characters that take no room still pass |
| W25 | low | arroyo:15416 `_step_v`, model.rs:268 | exit code 2 reads "no result" where the script says FAILED |
| W26 | low | view.rs:401, words.rs | wording, and one column with two meanings; see the table |

### W16. A step no longer has a terminal (toy, on a pseudo terminal)
| | stdout | stderr | CARGO_TERM_COLOR | `ls --color=auto` |
|---|---|---|---|---|
| bare | terminal | terminal | not set | coloured |
| with the record | **pipe** | **pipe** | **always** | plain |

- A person loses cargo's progress bar, during steps that take minutes. Test and compiler programs that ask for a terminal lose their colours too.
- Every child now gets `CARGO_TERM_COLOR=always`. A test that starts cargo and reads its text gets colour codes, on a terminal only.
- The ledger and the QUEUE say so openly. writer.rs:137 leaves it out of the test. It is still a change of output.
- **Which cure.** When stdout or stderr is a terminal, do not capture: run the command bare, and write only the step's begin, end and code. The view then says "This step keeps no log.", which is true, and the person has the text in front of them. Agents and CI use pipes and files, so their logs stay.
- I advise against a pseudo terminal: it brings window size, Ctrl-Z, line endings and a new way to hang, into the tool everything stands on.
- Drop the CARGO_TERM_COLOR line with it.

### W17. The copier can turn a good step red (toy)
| case | bare | with the record |
|---|---|---|
| `scripts/step-copy.py` goes away between two steps | status 0, all text | **status 141, the step's text is lost** |
| the copier is killed in mid step | status 0, all text | **status 141, the rest is lost** |

- The first: `_run_open` tries the copier once, but each step starts it again from the tree. Someone switches that worktree to an older commit while a long `check` runs. The next step writes into a closed pipe and dies. The message does not say why.
- The second: `pkill python3`, or the system short of memory.
- **Cure.** Copy the copier into the run's own folder in `_run_open` and start it from there. Before each step ask that it is there, else run bare. The second case cannot be closed fully while a pipe stands between. Say so in the ledger, and name it in the step's `why`.

### W18. "passed" with things not run
The rule in model.rs is right. The writer does not tell it enough.
- `battery` is one step. A leg of another board that it skips is printed ("leg(s) skipped", arroyo:14073), returns 0, and is not in the record. The view says **passed**.
- The `check` inside a battery reads "passed in part" when run alone, because its tests are not counted. Inside the battery that is lost.
- Each nested boot replaces `boot.log`, so only the last boot's SKIP lines are counted (battery, test-install).
- Only three places call `_run_boot_log` (5396, 6164, 13318). The QEMU starts at 4950, 10487, 13148 and 13491 do not. Nor is it said when the log could not be linked.
- **Cure.** Until those verbs have steps, let `_run_exit` write `notrun=1`, or a "not counted" mark, for a one-step verb whose parts it cannot see. "passed in part" is then true.

### W19. No switch
A search of arroyo found no knob. If the recorder misbehaves, a person's only way out is to put a file in the place of `target/runs`. Then steps do run bare (toy: no folder, and a folder that may not be written).
Even so arroyo is not the base: the EXIT trap, `_run_stop` and the changed kernel8 trap stay, and `host-tests` runs two more crates. **Cure:** `UNAOS_NO_WATCH=1` returns at the top of `_run_open`; name it in the usage text.

### W20. The new tests can redden `check`
Both crates joined the `host-tests` step, which every developer runs.
- `clean(1<<20 sequences)` must end within 5 s in a debug build. `a_process_a_step_leaves_behind…` must end within 6 s. Others wait 20 s at most.
- `Fixture::new` stops the test when less than 512 MB is free, though the writer itself goes on there.
- It has happened once: the only whole `check` was red in part from two of these tests (check.txt). That cause (INT ignored) is cured.
- **Cure.** Count work, not seconds. Print NOT RUN when the disk is low.

### W21. bash 3.2 (reading; none here to try)
arroyo starts with `#!/bin/bash`, which is 3.2 on macOS. As I remember, `$!` names a process substitution only since bash 4.4. Before that it is empty or an older background pid.
- Empty: arroyo does not wait, so a step's last lines can come after the next heading, or after arroyo has ended.
- Older pid: `kill -USR1` goes to whatever has that number now.
- The base uses newer bash only in `knoboff`, so `check` could run there before. **Cure:** no capture when `BASH_VERSINFO` is below 4.4. QUEUE has BUILDWATCH-MAC for the trial; this guard should not wait for it.
- The rest looked fine for 3.2: `printf %(…)T` falls back to `date`; no `wait -n`, `coproc`, `mapfile`, `${x^^}` or associative array was added.

### W22. What a step leaves behind (toy)
A process that wrote every 0.5 s for 3 s: bare, it lived and all six lines came. With the record it died at its third line, and the step took 1 s longer. No step of `check` is known to leave one. State it in the ledger, which now says only "holds it a second at most".

### W23. A line that is slow to clean (reading and arithmetic)
The `open` flag stops the search only when neither ending is found. A line of `ESC ] BEL` repeated has the first ending each time, so the search for the other (`ESC \`) runs to the end of the line each time. A 256 KB line has about 87,000 of them. The same searches took about 3 s in Python (sampled), on each paint. The builder's test covers only the unended case. **Cure:** one forward search for whichever ending comes first.

### W24. Characters
Not in `harmful`: U+034F, U+115F, U+1160, U+180B-180E, U+3164, U+FE00-FE0F, U+E0100-E01EF. Two branch names can look the same. No danger to the terminal.

### W25. Exit code 2
`_step_v` turns 2 into "no result". When that is the only bad step, the build reads "no result", in yellow, though arroyo printed "FAILED" and returned 1. A script with a syntax error also gives 2. It is never green. Better: when the run's own code is not 0, the state is "failed".

## 1. W1-W15

| # | now | where |
|---|---|---|
| W1 | closed off a terminal; open on one (W16) | `_step_run`; writer.rs:185 |
| W2 | closed with a stand-in; no real QEMU was run | `_run_stop`, arroyo:11636; writer.rs:236 |
| W3 | closed: a slow reader is waited for | step-copy.py `put`; writer.rs:203 |
| W4 | closed: own copy at the end, a killed run's link is dropped by the next run | `_run_keep`, `_run_one`; writer.rs:265 |
| W5 | closed | `_run_open`; writer.rs:298 |
| W6 | closed | model.rs:289 |
| W7 | closed for 126 and 127; code 2 is W25 | words.rs:199, model.rs:206 |
| W8 | closed | view.rs:540 |
| W9 | mostly: bytes per stream, timing, kills and a terminal are tested; what the child sees and a lost copier are not | writer.rs:137-182 |
| W10 | partly (W24) | clean.rs:11 |
| W11 | partly: the pause is there, the search is W23 | main.rs:55, clean.rs:23 |
| W12 | closed: no plan is "passed in part" | model.rs:277 |
| W13 | closed | run-watch.sh |
| W14 | closed: 20 runs, 2 GB, 64 MB a log | `_run_tidy`, `_run_keep` |
| W15 | mostly (table below) | words.rs |

## 2. arroyo: one step from end to end
- **Start.** The command runs in the same shell, same process group, same stdin (a heredoc still reaches it). New for it: pipes for output, `ARROYO_RUN`, `ARROYO_RUN_PID`, `ARROYO_RUN_VERB`. Descriptors 7 and 8 are closed for it. USR1 is put back before it starts.
- **Status.** `"$@" … || rc=$?`, no pipeline, so no PIPESTATUS. A bare call still stops the script under `set -e`.
- **End.** 7 and 8 closed, USR1 until each copier has gone, `wait`. No copier was left after any toy.
- **Order.** Kept when both streams go to one place (toy). Two places: each in its own order.
- **Signals.** TERM to arroyo alone: 143, the same as bare (toy). HUP, and INT to the group, by the builder's tests. INT to the pid alone: as before. The child of a stopped step lives on, as before.
- **Traps.** The base had one EXIT trap, kernel8's lock. The new one calls it first and then `_run_exit`. No other trap is overwritten.
- **`_run_stop`** also runs when a verb ends by `exit 1`. It looks only below this process, and may take 3 s. I found no verb that means to leave QEMU running.
- **Where it cannot write** (toy): `target` missing; `target` not writable. Same text, same status. A full disk was only stood in for, with a file size limit on the copier: the log stopped, the text and status stayed.
- **Two at once** (toy): two folders, both right. **Nested:** same tree, one run; another tree, its own.
- **`_run_done`** is now the script's last command. No case arm I read ended in a non-zero status that it would hide.

## 3. The time
- **The 2 h 25 min is not the recorder's, by reading.** 2 h 1 min of it was `kernel-features`: 98 legs at about 74 s. Those legs write straight to a file, as before; the record adds two or three short lines a leg.
- An earlier whole `check` with the same 98 legs took 79 min (wave36-local/l1-check2.txt, other commit). The design gives no figure for a check. arroyo's comments give 7 s a leg on a quiet machine, for 55 legs. The load during this run was not written down, and no run with and without the record was made side by side. **So the cause of the slowness is not shown.** One pair of the same warm step would settle it.
- Cost (toy): about 0.04 s a step, so 1 to 2 s a `check`; 3,000,000 short lines took 0.89 s instead of 0.51 s. Nothing is done per line.

## 4. aule_core
- I found no way for a killed, cut, damaged or too long record to read "passed". Red is asked first. W18 is the hole, and it is in the writer.
- A step that failed and was tried again and passed counts as passed; the first try stays in the list. No writer does that today. A record written by hand can of course claim anything.
- Two writers in one record: a second `end`, or an end without its step, counts as damage.
- **Escapes: no finding.** Every text field of a record passes `clean`, the folder name too, log lines on each row, and `--once` prints the same strings. ESC, C0, DEL and C1 become `?`.
- Bounds: 520 KB a record, 24 MB in all, 200 runs, 2,000 steps, 5,000 results. The arithmetic I read is checked or saturating.
- No percentage and no time left anywhere. "last time this took …" is a fact, not a guess.

## 5. The sentences

**The status line.** `52 of 56` is steps that ended; 50 + 2 = 52 ended, 4 not run, sum 56. The sense is right, but nothing says "steps". Better: `52 of 56 steps`. `20:22` is when it **ended**; for a running build the same column is when it **started**. Better: `ended 20:22`, `since 17:56`.

| sentence or word | state that shows it | mark |
|---|---|---|
| Builds / Keys / Steps | titles | ok |
| What is red | title | say "What failed" |
| {n} running, {n} failed or ended early today | first line | ok; "no result" is not counted |
| No builds found. They show up here when someone runs ./arroyo in a worktree of this repository. | empty | programmers' words; also shown when the records were deleted with `target`. "No builds found. A build shows up here when it starts." |
| Showing the newest {n} of {n} builds. | list cut | ok |
| {n} more build(s) … you may not read it / them. | refused | ok |
| The four foot lines (Enter opens a build …; Enter or l …; f first error …; Esc back) | feet | ok |
| running / passed / passed in part / incomplete / stopped / failed / gone / not known / cannot be read | a build | ok |
| no result | a build | can be false: W25 |
| passed / failed / cut off / no result / not run / running / not started yet / did not finish | a step | ok |
| time not known; {n} s, min, h; 14:02; B, KB, MB | times, sizes | ok |
| {n} of {n} | beside the bar | add "steps" |
| {n} passed   {n} not run   {n} failed | red row, screen | ok |
| {n} without a result / {n} not started yet | screen | ok |
| started {t}, {t} so far / started {t}, took {t} | screen | ok |
| features: {list} | screen | programmers only; acceptable there |
| + and "+ after the commit: files had been changed since that commit." | changed files | "commit" is a programmer's word; acceptable |
| first red: {step} | row | "first to fail: {step}" |
| in {step} / it was in {step} | row | ok |
| last time this took {t} | running step | ok |
| No output for {t}. (Last time this step took {t}.) | quiet 60 s | ok |
| tests not counted | test step | ok |
| Some tests may have skipped themselves. This view cannot tell. | such a step | ok |
| Nothing failed, but {n} step(s) or test(s) … not run. | passed in part | ok |
| Nothing failed, but {n} line(s) of the boot's log say(s) that something was skipped. | passed in part | "the boot's log" is unclear: "the test machine's log" |
| Nothing failed, but the tests of {n} step(s) were not counted, so some may not have run. | passed in part | ok |
| Nothing failed, but the list of planned steps is missing from the record, so some may not have run. | passed in part | ok |
| The build says it passed, but {n} planned step(s) did not finish. It is not a pass. | incomplete | ok |
| The build says it passed, but its record does not show it. It is not a pass. | incomplete | ok |
| {n} line(s) of this record … damaged and left out. (So it cannot be called passed.) | damaged | ok |
| This record is too long. … cannot be called passed. | over 512 KB | ok |
| This record is in a form this program does not know. … | unreadable | ok |
| {step} failed (exit code {n}). / {step} failed. | failed | "exit code" is a programmer's word; acceptable |
| {step} failed: {program} was not found. / a program it needs was not found. / … could not be started. | 127, 126 | ok |
| The build failed before its first step. / … between two steps. | failed | ok |
| The build ended early, in {step} / before its first step / between two steps. It is not a pass. | stopped | ok |
| The build is gone and did not say how it ended. (It was in {step}.) It is not a pass. | gone | ok |
| The build ended without a result. It is not a pass. | no result | can be false: W25 |
| (Nothing new for {t}.) It cannot be seen from here whether the build is still going. | not known | ok |
| {n} line(s) say(s) that something was skipped | step | ok |
| {n} of {n} / {n} done | step with results | ok |
| {size}, {n} line(s) that look(s) like (an) error(s), last output {t} ago | log | ok |
| Reading the log: {size} of {size} | log | ok |
| showing new lines as they come / this is the end of the log / press End to go to the last line | log | ok |
| The log started over. This is the new one. | log | ok |
| (long line: {n} more characters) | log | ok |
| Nothing in the log yet. / There is nothing in this log. | empty log | ok |
| The log has not been started yet. / This step did not run, so it has no log. | no log | ok |
| This step keeps no log. | no log | ok; W16's cure would show it more: add "Its text was shown on the terminal." |
| The log is not there any more. | gone | ok |
| This log is outside the build's folder and is not opened from here. | refused | ok |
| The log cannot be opened: it is not a file. / you may not read it. / reading it failed. | refused | ok |
| No line in this log / so far / further down / further up looks like an error. | f, n, N | ok |
| The key sheet | keys.rs | ok |
| This is not a terminal. Try: ./arroyo watch --once | no terminal | ok |
| Building the view. The first time this takes a few seconds. | first start | ok: it took about 2 s here |
| The view could not be built. The builds themselves are not touched by this. | cargo failed | ok |
| (arroyo: the first {n} bytes of this log were not kept) | written into a long log | ok |

On a build's screen "What is red" shows the step's name twice: `! host-tests   host-tests failed (exit code 101).`

## 6. `./arroyo watch --once`
Run once in the builder's worktree. `unaos/target` was not there, so it built the view first: about 2 s, by the files' times. It asked no server (`--offline`). It printed:

```
Building the view. The first time this takes a few seconds.
Builds   0 running, 0 failed or ended early today
No builds found. They show up here when someone runs ./arroyo in a worktree of this repository.
```

- `git status --porcelain` after it: empty. Left behind: `unaos/target/watch`, which git ignores.
- The builder's records had gone with `target`, so I saw no real row; those in section 5 are from the evidence.
- My wrapper lost the process's exit code.

## 7. Guarded files, unsafe, dependencies
- None of the guarded files changed. `git diff --stat … -- unaos/crates/kernel` is empty.
- No `unsafe`; both crates forbid it. Cargo.lock gains only `aule-watch` and `aule_core`. Nothing from the network.
- check-roots.sh takes one optional `_step_run <name>` before `cargo`; not looser.

## Not read, not tried
- No cargo test, no `check`, no QEMU verb was run by me. The test results are the builder's.
- The only whole `check` was at af4fe7c3f with changed files, rc=1. None at 23a523b11.
- arroyo outside the changed lines: the entry `case`, `battery`'s skip handling and the places that start QEMU, in part.
- aule_core tests.rs: only its delta. term.rs: the part that turns keys into acts was not read. BUILDWATCH.md: searched only.
- bash 3.2, macOS, a really full disk, a network disk, a real QEMU, a folder made by another user.
