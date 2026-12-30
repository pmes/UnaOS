# Review of ab0ce463d (exec-buildwatch), delta c8dbf26a0..ab0ce463d

Read by sha. Nothing of the repo was built or run. "Toy" = the writer block cut out of `ab0ce463d:unaos/arroyo` and run in `toy/` here (bash, Linux).
"Reading" = the source only. `arroyo:N` is a line at ab0ce463d.

## Verdict

**The branch may go to the remote. It may not be merged into the trunk yet.** W1 and W2 change what a build does for every user; W3, W4 and W5 are small and belong in the same cure.
The core is sound: I found no way for a run that was killed, cut off or damaged to be shown as passed, except a lost `plan` line (W12).

## Findings

| # | severity | where | finding |
|---|---|---|---|
| W1 | **high** | arroyo:15391 `_step_run` | output withheld until the step ends; stderr merged; lost if the run is killed |
| W2 | **high** | arroyo:11636 with 13319 | a TERM of `kernel8-test` now leaves QEMU running |
| W3 | medium | arroyo:15400 | on a slow or paused terminal the end of a step's text is cut |
| W4 | medium | arroyo:15344 `_run_one` | an old run shows the text of a later run |
| W5 | medium | arroyo:15317 | an id collision deletes the other run's record |
| W6 | medium | model.rs:275 `rank` | old failures stand above builds that are running |
| W7 | medium | arroyo:15379, model.rs:263, view.rs:633 | a missing program is reported as "between two steps" |
| W8 | medium | view.rs:537 | an unchecked addition: a panic in a debug build |
| W9 | medium | writer.rs:111-133 | the "nothing changed" test cannot see W1, W2 or W3 |
| W10 | low | clean.rs:10 | zero-width characters pass |
| W11 | low | clean.rs:21, log.rs:189, main.rs:54 | a hostile log can freeze the view or keep it busy |
| W12 | low | record.rs:165 | a lost `plan` line can still read as passed |
| W13 | low | run-watch.sh:11 | the first start is silent, and cargo may change Cargo.lock or use the network |
| W14 | low | arroyo:15344, 15374, 15346 | hard links keep the space of deleted logs |
| W15 | low | words.rs, README.md, docs | wording; see the sentence table and section 8 |

### W1. Output is withheld, merged, and lost on a kill (toy; seat's question 1)
`"$@" > "$log" 2>&1`, then `cat "$log"`.
- Toy: a step printing for 2 s into a pipe: every line arrives at the end; stderr of the caller: 0 bytes, all of it on stdout.
- Toy: TERM in mid step: the caller's file has **0 bytes**; six lines are only in the step's log. So a CI job or agent that hits its time limit sees nothing of the step that hung. Neither the commit nor the ledger says this.
- `./arroyo check 2>err.txt` gives an empty err.txt, on a terminal too.
- A watchdog that stops a command after a quiet time will stop a healthy long step.
- **Which verbs:** only steps run through `_step_run`, all in `check_both`: 26 call sites (27 steps), among them the two default kernel builds, bootloader, user crates and every `cargo test`. Not changed: kernel-features legs and `gates` (they already wrote to files), and all other verbs, also when run inside `battery`.
- **Callers:** no script in the tree parses `check`'s stdout or needs its stderr apart. boot-leg.sh:56, twoboot.sh:214-301 and foldleg.sh:44 call verbs that are not affected, and merge the streams themselves. The harm is to people, agents and CI outside the tree.
- **Fix.** Off a terminal, one `tee -a` per stream, and a bounded wait:
  `"$@" > >(trap '' INT TERM; exec tee -a "$log") 2> >(trap '' INT TERM; exec tee -a "$log" >&2) || rc=$?`, then wait at most 1 s for the tees.
  Toy `toy/fix.sh`: lines come as they are written, the two streams stay apart, the log holds both, status 7 is kept, a process left behind for 4 s delays the build by 1 s, and 200 short steps stayed in order. This is not the design's `tee` pipe, which waited for the leftover.
  Not tried: bash 3.2, Ctrl-C with it, a full disk. Order between the two streams is not promised.

### W2. A killed kernel8-test leaves QEMU behind (toy with a stand-in, and reading)
The old trap on INT and TERM dropped the lock and let the script go on, so it reached `kill "$qpid"` in `qemu_wait_or_complete`. The new trap is on EXIT only, so bash dies at once. QEMU was started with `&` (arroyo:13319) and nothing stops it: it has no time limit of its own.
Toy: old trap: the background child is reaped. New trap: status 143, **child still alive**. Case: an agent stops `kernel8-test 210` by its pid; QEMU keeps a core, port 4463 and the card image. A kill of the whole group, as `timeout` sends, still reaches QEMU.
The typist `k8_type.py` is left too, until its budget ends. Stopping the build is right. **Fix:** keep the two pids in globals and kill them in the EXIT trap. `install_pi` also starts QEMU with `&` after `kernel8` and needs the same.

### W3. The end of the text is cut on a slow terminal (toy)
`sleep 0.3; kill tail`. On a pseudo terminal read at full speed: 400,001 of 400,001 lines, five times. With a reader that paused 2 s: **13,616 of 400,001**. Cases: ssh, Ctrl-S, a terminal multiplexer in copy mode. In a red step the lost part is the error. The log file is whole.
**Fix:** use W1's way on a terminal as well, or let `tail` end by itself when it has shown the file's last byte. The 0.3 s per step also adds about 8 s to a `check`.

### W4. The log of a later run is shown for an earlier one (toy)
A one-step verb hard-links the caller's own output file as `output.log`. `>` on the same name empties the same file.
Toy: run one and run two, each `> k.log`: both runs' `output.log` say `RUN-TWO`. Case: `./arroyo kernel8 > k.log` fails, is run again and passes; the failed run then opens on a clean log.
The design had a sentence for this ("A later run used the same log file"); it was dropped. **Fix:** at the run's end replace the link by a copy, up to a size limit, or note the file's size and time at `end` and say so when they differ.

### W5. A collision deletes a record (toy)
`mkdir -m 700 "$d"` fails when the folder exists, and the error branch runs `rm -rf "$d"`. Toy: first record there: yes; after a second open with the same id: no. The same second and pid can meet when two containers share a worktree. The design asked for a `-2` name.
**Fix:** remove only a folder this call made. The build itself is not harmed.

### W6. Running builds are not at the top (reading)
Order: Failed and Died (any age), then running, then the rest. Each worktree keeps 20 runs, and a killed run stays for 7 days. With many worktrees the first screen is old failures, and the running build the owner wants is below it.
evidence/buildwatch/term.txt shows it already: two ended runs above the running one. BUILDWATCH-MEASURE section 7 says: running with something red, running, then ended, newest first. Its closing list says only "red ones first", so this is the seat's to settle; I recommend section 7.

### W7. A missing program gets the wrong sentence (toy for the record, reading for the view)
Status 127 or 126 becomes `notrun`; the run ends with rc=1. No step is red and none is open, so the view says "The build failed between two steps." and names no step. Case: python3 not installed; `gates` gives 127 for MISSING. The state "failed" is right. **Fix:** when nothing is red, name the ended step whose code is not 0.
Beside it: status 2 becomes `noverdict`, so a `check` that prints "check FAILED" and returns 1 is shown as "no result ... neither passed nor failed". That follows the table, but the sentence is stronger than the fact.

### W8. An addition that can overflow (reading)
`s.passed.unwrap_or(0) + of(Verdict::Pass)`. A `step-end` with `pass=18446744073709551615` and one passed result in that step panics where overflow is checked; in the release build it wraps and shows 0. lib.rs says "no input can panic". The noise test has that number for `notrun` and `of`, not for `pass`. **Fix:** `saturating_add`, and one row in the test.

### W9. The test that nothing changes (reading)
The stand-in never writes to stderr, and the test compares only text and status, so W1 passes it. Nothing tests: arrival time, separate streams, a caller killed in mid step, a terminal (`-t 1`), the changed kernel8 trap, two runs sharing one log name.
As root the read-only case tests nothing, because root can write. With under 512 MB free there are no step logs, so two tests wait 20 s and fail.

### W10-W14 (reading, but the hard links by toy)
- **W10.** `harmful` lacks U+200B-200D, U+2060-2064, U+00AD, U+FFF9-FFFB and U+E0000-E007F. Two branch names can look the same. ESC, C0, DEL, C1 (as bytes and as letters), direction marks, line separators and broken UTF-8 are handled.
- **W11.** Each unended `ESC ]` searches the rest of the line. A 256 KB line of only these is about 128,000 searches of up to 256 KB, on each paint. A sparse log of many TB keeps `busy()` true, so one core stays in use while it is open. Limit the search to some KB, and give the scan a pause.
- **W12.** Named in the builder's own test. A lost `plan` line with every begun step passed is `passed`. Cheap cure: `planned=<n>` on the `end` line.
- **W13.** `cargo build -q` prints nothing while it builds: no "building the view". Without `--locked --offline`, a Cargo.toml edited in that tree lets cargo rewrite Cargo.lock or fetch. Add both flags and one line of text. It has its own target folder, so it does not wait for a running build's target lock; it writes no run record, since `watch` leaves arroyo at line 46.
- **W14.** A log the caller deletes stays on disk in up to 20 runs (link count 2 after `rm`). Boot logs too. Say it, or cap by bytes.

## 1. Writer: what I looked for and did not find
- All removed lines read. Each is the same command with `_step_run <name>` before it, the trap (W2), the usage text, or `rm -f` of a serial log.
- `set -e`: every new function returns 0 except `_step_run`; bare calls still stop the script. `_run_open` is under `||`. No case arm ends in a bare `a && b`, so `_run_done` hides no status.
- Working directory unchanged. `ARROYO_RUN*` is new in children's environment. On a terminal `CARGO_TERM_COLOR=always` is new, and the cargo progress bar is gone.
- No record possible (a file in the place, a read-only folder): the command runs bare. The kernel8 trap changes even then.
- A disk that fills up in mid step makes the step's own writes fail, where a pipe would not. The 512 MB test makes it rare. W1's fix removes it, by reading.
- The serial log now exists, empty, before QEMU starts. Nothing in the tree that I read waits only for its existence.
- `battery` defines its own `_step` over the record's `_step` when it runs. Harmless today; rename the record's.

## 2. Signals and ends
- `done=1` is written only by the last line. TERM, INT, HUP: `rc=0 done=0`, shown as stopped (toy: TERM, and Ctrl-C on a pseudo terminal; no `tail` was left). KILL: no `end`, shown as died.
- A nested arroyo in the same tree joins and writes nothing but the boot log; in another tree it has its own run. `exec` keeps the pid and the run.
- Parallel legs: each line is one short append (reading).
- A step in a `( )` can go on after its parent was killed and write its end after `end`. The run then reads stopped or failed, never passed.
- Red recorded as passed: not found. Passed recorded as failed: not found. Red recorded as "no result": yes, see W7.

## 3. Core
State table: each row of the corrected table is there, "passed in part" included, and has a test. "Not run" is in the counts, and stops green. `no_std`, `forbid(unsafe_code)`, no dependency. Limits: 512 KB + 8 KB of a record, 8 KB a line, 2,000 steps, 5,000 results, 200 runs, 24 MB in all.
Cleaning is on every path I followed to the screen and to `--once`. A log must be a plain name; the host refuses links, pipes, devices and folders, and compares the open file with its place. Hard links cannot be refused, since the writer uses them.
A second try of a step replaces the first in the state; the first stays in the list.

## 4. Terminal
The mode is put back by `Drop` and again by the script; the evidence lists q, TERM, HUP, INT, Ctrl-C and a killed program. Idle: one turn a second, at most 200 records looked at, one `stty` started, and the worktrees listed every 5 s from git's folder without git. 1,600 worktrees are within the limit of 4,096.
A log replaced, shortened or deleted has a sentence. A file emptied and grown past its old size between two looks is not noticed. `--once` is plain text and exits 0, also when the tool could not be built.
A run whose record may not be read is left out of the list without a word.

## 5. Dependencies
Two new workspace members in Cargo.lock, nothing from the network. `handlers/aule` untouched.

## 6. Every sentence, for the owner
Mark: ok, or what is wrong.

| sentence or word | when | mark |
|---|---|---|
| Builds / Keys / What is red / Steps | titles | ok |
| No builds yet. They show up here when someone runs ./arroyo. | empty list | also shown when no worktree was found |
| Enter opens a build   l its live log   ? keys   q quit | foot | ok |
| Enter or l opens the log   Esc back   ? keys | foot | ok |
| f first red line   n next   N previous   Esc back   ? keys | foot | "red line" and "lines that look like errors" are one thing with two names |
| Esc back | foot of the keys | ok |
| running / not started yet / not run / did not finish | a step | ok |
| time not known | no usable clock | ok |
| tests not counted | a cargo test step | ok |
| + | after a commit: changed files | unclear; explained nowhere |
| Some tests may have skipped themselves. This view cannot tell. | any ended test step | will be wrong once tests are counted |
| The build ended early, before its first step. It is not a pass. | stopped | ok |
| The build failed before its first step. | failed | ok |
| The build failed between two steps. | failed, none red or open | wrong for a missing program (W7) |
| The build is gone and did not say how it ended. It is not a pass. | died, no open step | ok |
| The build ended without a result. It neither passed nor failed. | no result | too strong: the script itself may say FAILED. Better: "It is not a pass." |
| This record is too long. Only its first part and its end are shown, so it cannot be called passed. | record over the limit | ok |
| This record is in a form this program does not know. A newer version may read it. | cannot be read | ok |
| This step keeps no log. | no log | ok |
| The log has not been started yet. | step not begun | wrong when the build is over: it never will be |
| Nothing in the log yet. | empty log | the same |
| The log is not there any more. | log gone | ok |
| This log is outside the build's folder and is not opened from here. | bad name or a link | ok |
| The log started over. This is the new one. | log replaced | ok |
| showing new lines as they come | at the end of a log | also shown for a build that is over |
| End goes back to the newest line | scrolled up | "Press End to go back" is clearer |
| No line in this log looks like an error. | `f`, none | ok |
| No line so far looks like an error. The log is still being read. | `f`, still reading | ok |
| No red line further down. / No red line further up. | `n`, `N` | ok |
| passed / passed in part / incomplete / stopped / failed / no result / running / died / not known / cannot be read | states | "died": "gone" fits its sentence better |
| passed / failed / cut off / no result / not run | step results | ok |
| {n} s / {n} min / {n} h {n} min; {n} B, KB, MB | times, sizes | ok |
| {n} running, {n} failed today | first line | "died" is not counted |
| {n} passed   {n} not run   {n} failed | counts | ok |
| {n} without a result / {n} not started yet | counts | ok |
| {n} of {n} / {n} done | progress | ok |
| started {t}, {t} so far / started {t}, took {t} | head | ok |
| features: {list} | head | programmers only |
| first red: {step} | row | ok |
| in {step} / it was in {step} | row | ok |
| Nothing failed, but {n} were not run. | passed in part | {n} of what? "1 were" |
| Nothing failed, but {n} lines of the boot's log say that something was skipped. | passed in part | ok; "1 lines" |
| Nothing failed, but the tests of {n} steps were not counted, so some may not have run. | passed in part | ok |
| The build says it passed, but {n} planned steps did not finish. It is not a pass. | incomplete | ok |
| The build says it passed, but its record does not show it. It is not a pass. | incomplete | ok |
| {n} lines of this record are damaged and were left out. So it cannot be called passed. | damaged | odd beside "failed" |
| The build ended early, in {step}. It is not a pass. | stopped | ok |
| The build ended early, between two steps. It is not a pass. | stopped | ok |
| The build is gone and did not say how it ended. It was in {step}. It is not a pass. | died | ok |
| Nothing new for {t}. It cannot be seen from here whether the build is still going. | not known | may read "for time not known" |
| {step} failed (exit code {n}). / {step} failed. | failed | "exit code" is for programmers |
| last time this took {t} | running | ok |
| No output for {t}. Last time this step took {t}. / No output for {t}. | quiet 60 s | ok |
| {n} lines say that something was skipped | step | ok |
| Showing the newest {n} of {n} builds. | long list | also shown when a record could not be read |
| {size}, {n} lines that look like errors, last output {t} ago / more than {n} | log head | "1 lines" |
| Reading the log: {size} of {size} | log head | ok |
| (long line: {n} more characters) | log | ok |
| The log cannot be opened: it is not a file. / you may not read it. / reading it failed. | refused | ok |
| **Keys:** move; move by a page; go to the start, the end; in a log, End shows new lines as they come; in a log, see the rest of long lines; open; back; open the live log; first red line; next, previous red line; these keys; quit; the builds go on | key sheet | "red line" as above |
| This is not a terminal. Try: ./arroyo watch --once | main.rs:36 | outside words.rs |
| The view could not be built. The builds themselves are not touched by this. | run-watch.sh:12 | outside words.rs |

States without a sentence: passed and running (their word and row say it). Missing: a log used again by a later run (W4); a record that may not be read. The rule "every sentence is in words.rs" has the last two as exceptions.

## 7. Tests
44 = 32 + 5 + 7, as the evidence lists. writer.rs does run the shell block, cut out of arroyo, in a small script of its own; it does not run arroyo's `check`. One test prints NOT RUN where there is no /proc; nothing else rests on printing. Gaps: W8, W9, W10.

## 8. Docs, gates
- LEDGER SR10700 is in form and names what was not run (whole `check`, QEMU, full disk, bash 3.2, macOS). It says the output is the same; that holds for stdout text and status only, and it leaves out the loss on a kill (W1) and the QEMU left behind (W2).
- README "every run of every worktree": worktrees on older commits write no record, and `state`, `mbench` and `clean` have none. handlers.md leaves BUILDWATCH-STEPS out of its owed list. arroyo still says "20 crates"; there are now 22.
- check-roots.sh: the pattern takes one optional `_step_run <name>` before `cargo`; `check|build` is still asked for. Not looser. oneface.registry: rows for a new app only; no row of another app changed.

## 9. Guarded files
None of them, nor any kernel source, is in `git diff --name-only`.

## Not read, not tried
- The real `./arroyo check`, any QEMU verb, any cargo command, the aule-watch program itself: not run.
- arroyo was not read outside these: the changed regions, the entry `case`, the k8 lock, `test_kernel8`, `qemu_wait_or_complete`, and parts of `battery` and `test_x86_64`. `install_pi` was read in part; `run_kernel8`, `knoboff` and `esp_*` were not read.
- BUILDWATCH.md: searched, not read whole. oneface-check.py and test-roots.sh: only searched.
- bash 3.2, macOS, a really full disk, a network disk. W2 was shown with `sleep` in QEMU's place.
