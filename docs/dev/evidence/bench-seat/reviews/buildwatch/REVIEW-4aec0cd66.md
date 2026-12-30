# BUILDWATCH, the whole branch c8dbf26a0..4aec0cd66, read fresh

"Toy" = the writer block cut out of `unaos/arroyo` at 4aec0cd66, in a small script of mine (`r5/`; bash 5.3.9, Linux). All else is by reading. No cargo, no arroyo, no QEMU was run.

## Verdict: INTO THE TRUNK AFTER THESE EXACT CHANGES

1. **W41.** `tools/aule-watch/tests/writer.rs`: take `UNAOS_WATCH` out of the environment wherever the three `ARROYO_RUN*` names are taken out (lines 85, 148, 172, 414, 439).
2. **W42.** `writer.rs:83`: in the python starter set SIGHUP and SIGTERM back to their default, beside SIGINT and SIGPIPE.
3. **W43.** `unaos/scripts/run-watch.sh:11-16`: no cargo. Start `$BIN` when it is there and no source file of the two crates is newer. Else build with `rustc` directly: two calls (`aule_core` as an rlib, then `aule-watch` with `--extern`), into `target/watch`. Neither crate has another dependency. If that build fails and an old `$BIN` is there, start that one and say so.
4. **W45.** `unaos/arroyo:15382`: `rm -rf -- "${d:?}" 2>/dev/null || :`.
5. **W46, W47.** The wrong sentences: table in section 6.
6. **W44.** Either the cure below, or one line in signals.md that says it. It is the one known place where a recorded run prints something else than the base.

W48 to W50 can follow later. The writer block itself needs no other change.

## Findings

| # | severity | where | what |
|---|---|---|---|
| W41 | **high** | writer.rs:85, 148, 172, 414, 439; arroyo:9462 | `UNAOS_WATCH=0 ./arroyo check` turns host-tests red |
| W42 | **high** | writer.rs:83, 352-359 | `nohup ./arroyo check` turns host-tests red, after 10 minutes of waiting |
| W43 | **medium** | run-watch.sh:13 | each start of `watch` runs cargo, which can hold up a running build and add a line to its output |
| W44 | low | arroyo:15412-15418, called at 5396, 6164, 13318 | the serial log exists, empty, before QEMU: "(no serial log produced)" is no longer printed |
| W45 | low | arroyo:15382 | an old run's folder that cannot be removed prints an error into every later build |
| W46 | low to medium | view.rs:500, model.rs:252 | a build that is gone "took" the time until now |
| W47 | low | arroyo:15434, words.rs:41, :62; run-watch.sh | three sentences that can be false |
| W48 | low | arroyo:15097, 15412 | an old run's gate log can show a later run's text |
| W49 | low | record.rs:149, 166 | a second `run` or `plan` line is not damage |
| W50 | low | writer.rs, `unwrap` on every file it makes | a full disk turns these tests red |

### W41. The switch turns `check` red
The tests start the block with the environment of the `check` they run in, less the three `ARROYO_RUN*` names. `UNAOS_WATCH=0` stays in it. Then the block writes no record, and the tests ask for one (`only_run`, `once().contains("passed")`, ...).
- Toy: the block started that way gives rc 0 and no `target/runs`. `fs::read_dir(...).unwrap()` then panics, and `here` passes a panic on.
- Some tests first wait 5 minutes for "step two" and print NOT RUN.
- So the switch that promises "exactly as the base" makes this leg red on a good tree. The one test that sets the variable itself (line 537) does not show it.

### W42. `nohup`
A signal ignored by the starter stays ignored in all below, and bash cannot take it back. The starter line sets INT and PIPE back, not HUP. The same thing with INT made the only whole `check` red (check.txt).
- Toy, with that very starter line: HUP normal: status 129 at once. HUP ignored: the script ran to its end, status 0.
- In the test the step is `sleep 600`: `c.wait()` waits it out, then `status.signal() == Some(1)` fails. `check` takes over two hours, so `nohup` is a usual way to start it.

### W43. `watch` and cargo's lock
Flags: `cargo build -q --locked --offline --release -p aule-watch --target-dir "$U/target/watch"`. No network, no change of Cargo.lock. Its own folder, so no wait for the build folder's lock; a few MB by its size (not measured), removed by `./arroyo clean`.
- It runs at **every** start, also when the program is there.
- All cargos of one user share the package cache lock. cargo takes it while it works out the dependencies of the whole root workspace. A cargo of the watched build that starts then waits, and prints "Blocking waiting for file lock on package cache" on **its** stderr. The builder's own step.txt saw that line twice, from another build.
- The wait is short (that part only, not the compile), once per start of `watch`. No status changes. But the watched build's time and output do, which breaks the rule in spirit.
- Also: with a Cargo.toml in the middle of an edit, `--locked` fails and the view does not start, although a good program is there.
- "Never cargo while a run is active" would not do: runs in other worktrees and plain cargos hold the same lock. `rustc` takes no cargo lock.

### W44. The empty serial log
`_run_boot_log` makes the file so that it can give it a second name. When QEMU never starts (missing program, bad `UNAOS_QEMU_EXTRA`), the base has no file.
- Toy: base prints "(no serial log produced)", rc 4. With the record: nothing, rc 4.
- By reading, status is 4 in both (`-s` is asked, not `-f`). `qemu_run_sidecar` now writes a sidecar for the empty file, and arroyo:10376 copies an empty file where the copy failed before.
- Cure that keeps the rule whole: do not make the file; give it its second name in `_run_exit`, when it is there. Cost: no live serial log. If the live log matters more, write the difference down.

### W45. Text from the tidying
`du`, `awk` and `find` there are silent, the `rm` is not. Toy: 26 old runs, one not writable: rc 0, and "rm: cannot remove ..." on stderr in every later run. A run started with sudo leaves such a folder.

### W48. Gate logs
The run holds a hard link to `target/gates/<n>.log`. A later run with the record on removes the file first, so the old text stays. One with `UNAOS_WATCH=0`, or an arroyo of an older commit in that tree, writes into the same file. Toy: the first run's `gate-x.log` then held "second". View only. Cure: copy at `_step_end`. The legs of kernel-features are safe, their folder is removed first.

### W49. Two runs in one record
Cannot come from this writer: `mkdir` makes the folder or the run takes another name. In a hand-made record, a second `run` or `plan` line replaces the first without a word. A second `end`, or a `step-end` without an open step, is damage already. Cure: count a second `run` or `plan` as damage.

## 1. The hunks of unaos/arroyo (38 hunks, +226/-33)

(a) the record, (b) the verb, (c) neither.

| hunk (new line) | class | the one rule |
|---|---|---|
| 19 comment | b | - |
| 46 `watch` → exec | b | before the features; no other verb reaches it |
| 5396, 6164, 13318 `_run_boot_log` | a | W44; returns 0 always |
| 6319 `_RUN_V=truncated` | a | an assignment |
| 6450, 6453 `_step_result` | a | returns 0; `_rc` and `_failed` untouched |
| 8782 `_run_log`, 8794 `_step_result` (leg) | a | log made empty just before cargo's `>`; `.rc` is written before; both return 0 |
| 8822 `_run_step`, 9357 `_step_end` | a | return 0 |
| 9129-9133 plan, 9141 end of shell-syntax | a | return 0 |
| 9185 braces | a | the here-document still reaches python: nothing before it reads stdin |
| 9284, 9286 user-blob | a | `ensure_user_blob` stays a plain command, `set -e` as before |
| 9289, 9295, 9319, 9324, 9336 cargo | a | a red cargo: `_step_run` returns its status, `set -e` ends the script with it |
| 9367-9368 user crates | a | a function under `\|\|` before and after, so errexit is off in both |
| 9385, 9418, 9463, 9476 cargo test | a | `TMPDIR=... _step_run` reaches the child as before |
| 9466-9467 `-p aule_core -p aule-watch`, "22 crates" | **c** | neither record nor verb: the tests of both. Right to have, but it is how W41, W42 and W50 reach `check` |
| 9485-9757 the gates and host builds | a | wrapper only |
| 11636 the lock's trap | a | see below |
| 15094, 15097, 15100, 15106 gates | a | W48; `rc`, `worst` untouched |
| 15278-15446 the block | a | W45, else clean |
| 15448 `_run_open "$@" \|\| :` | a | errexit is off in all of it |
| 15645 `_run_drop` | a | removes only its own folder |
| 15647 usage line | b | - |
| 15651 `_run_done` | a | hands on `$?` |

No other (c). `check-roots.sh` learns the wrapper's name (needed by (a)); `oneface.registry` names the new core.

### The rule, point by point
- **Traps.** The base has one EXIT trap: `trap 'k8_lock_release' EXIT INT TERM`, and one RETURN trap in `gates_selftest` (untouched). Now `_run_open` sets an EXIT trap for recorded verbs, and the lock replaces it with one that lets go first and then ends the record. INT and TERM as before. Toy, base and now: `released, goes on, released`, status 6 in both. TERM without the lock: 143 in both.
- **set -e, pipefail.** The base has no pipefail. All in the block runs under `||`, or is an `[ ] ||` list, or a `local v; v="$(...)"` whose function ends in 0. Toy: record made unreadable, folder removed, folder read-only, each in mid step: status 9, 9, 0 as the step gave, stderr empty.
- **Reader gone.** Toy: 141 in both, stderr empty in both.
- **Streams closed (`>&-`, `2>&-`, `<&-`).** Toy: same status and text as with the switch off (the line number in bash's own message aside).
- **Descriptors.** None left open to a child (toy: 0, 1, 2 only). **Process groups:** none made. **umask:** not touched; the run's folder is 700.
- **Environment.** Three names: `ARROYO_RUN`, `_PID`, `_VERB`. Nothing in the tree but arroyo and these tests reads them. A nested arroyo of the same tree writes no run of its own, only its boot log's name.
- **`ARROYO_RUN=off`.** So the environment is not quite the base's. Nothing else reads it. Without it, `twoboot` and other scripts that clear every `UNAOS_` name would start an arroyo that records. Keep it; signals.md says so.
- **`target/` made early.** Only when it was not there. No step asks whether `target` itself exists. Two effects by reading: cargo writes its CACHEDIR.TAG only into a folder it makes itself, so a fresh tree has none; and a verb that fails on a fresh tree for want of `target/` now goes on.
- **Two at once.** One folder each, by `mkdir`. Two into the same output file: the older run loses its link, view only.
- **Time (toy, 20 runs held).** 83 ms against 5 ms for a run of two steps. At the end at most 64 MB are copied.
- **bash 3.2.** `printf '%(...)T'` falls back to `date`; no array or `${x@}` form that 3.2 lacks in the block. Not run there.

## 2. The stopping of QEMU
Gone without a rest: in the block the only `kill` is `kill -0`, there is no pid file and no function that signals. Toy, TERM to the script: 143, the background and the foreground child both left alive, base and now alike. The table in signals.md agrees with the code as I read it.

## 3. The readers
- **Bounds.** Record: 512 KB and the last 8 KB; 200 runs, 24 MB together. Log: a window of 256 KB, 4 MB a turn with a pause as long as the turn, 1,000 marks, 4,096 characters a line. A 100 GB log is read slowly in fixed memory.
- **Which file.** The record's `file=` path is never used. A log is one plain name in the run's folder, opened with O_NOFOLLOW and O_NONBLOCK; only `output.<device>-<inode>.log` may be a link, to that very file, regular, of the folder's owner. FIFO, device, folder: refused. No code writes.
- **Print sites.** main.rs:29 (`plain`), term.rs:64 (`span.text`), and two fixed strings. All file text in them comes through `field` or `clean`: verb, args, branch, sha, features, step names, reasons, worktree names, log lines. The caller's path is not shown.
- **Panics.** No `unwrap`, `expect` or `panic!` outside tests. Every index I followed is guarded or comes from the same list; sums of file numbers saturate or are checked.
- **Green.** `model.rs:274-304`: needs `end` with rc 0 and `done=1`, a plan, every planned step ended and whole, no damaged, partial or cut record. Cut short: no `end`, so never passed. Two mixed: W49.

## 4. The tests in `check`
- aule_core's tests have no clock and no files. writer.rs waits up to 5 minutes and then prints NOT RUN, so a slow machine is not red.
- Not hermetic: W41 (a variable), W42 (a signal), W50 (disk full: `unwrap`).
- They need python3, `ps --ppid`, `unshare` for one; 150 MB of memory for the small disk. On macOS `ps --ppid` fails: 5 minutes, then NOT RUN.
- All stays in cargo's own test folder.

## 5. Guarded files
None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs, and nothing under `unaos/crates`, is in the diff. Both crates `forbid(unsafe_code)`. No network code. Cargo.lock: only `aule-watch` and `aule_core`, no other dependency.

## 6. sentences.md: only the marks

| sentence | mark | instead |
|---|---|---|
| started {t}, took {t} | FALSE-POSSIBLE (W46): for a build that is gone or not known the time runs on to now. Killed yesterday: "took 26 h". The time column of the row too | gone, not known: "started {t}", and no time in the row |
| Its output went to the program that started the build. No log was kept. | FALSE-POSSIBLE (W47): also said for `> /dev/null` (toy: `out=caller`) | "Its output did not go to a file. No log was kept." |
| The view could not be built. The builds themselves are not touched by this. | FALSE-POSSIBLE until W43 is cured | true after it |
| Building the view. This happens once and can take a minute. | FALSE-POSSIBLE: it is built again after each change of its source, and then without a word | "Building the view. This can take a minute." Print it each time it is built |
| in {step}, No output for {t}. | UNCLEAR: a full sentence after a comma | "in {step}, no output for {t}" |

## Not tried
A whole `check` at this commit (nobody has run one: gates-r5.txt says so, and ledger-check there ended at 124, a time limit). Any QEMU verb. macOS, bash 3.2. How long cargo holds its lock. The Rust tests: W41 and W42 are the script side by toy, the asserts by reading.
