# BUILDWATCH round 6, 4aec0cd66..a9f028534 (branch from c8dbf26a0)

All by reading, by SHA. Nothing was built or run here.

## Verdict: YES. a9f028534 may be pushed and may go into the trunk as it stands.

The merge has one conflict, in docs/dev/LEDGER.md, to be settled by hand (section 6). No finding touches a build's status or output.
W51 and W52 are worth doing next: they are what a person meets first.

## Findings

| # | severity | where | what |
|---|---|---|---|
| W51 | medium | aule_core/src/view.rs `plain`, `run_row`, `open_log` | no view says where the live log is |
| W52 | medium | unaos/scripts/run-watch.sh, the `build_here` branch | the first `watch` in a tree is refused while a build runs there |
| W53 | low | view.rs `remark`, words.rs `counts` | the counts read as the failed step's |
| W54 | low | words.rs `count_line` | the header is hard to read |
| W55 | low | arroyo:13318 (`kernel8-test`); arroyo:6164 when the builder fails | an empty serial log can stay behind |
| W56 | low | run-watch.sh, the cargo line and `touch "$BIN"` | cargo can still hold up a build elsewhere; an edit during the build can be missed |

**W51.** In watch-check.txt the check writes into check.log. None of the three prints names that file, nor `l`. The record holds the path
(`file=`, arroyo `_run_file`), but nothing in aule_core reads that field, so the live view does not show it either: its title is
"check / host-tests". In the live view `l` opens the log itself, so the owner's wish is met there. With `--once` (also what a pipe or an agent gets)
a person learns that host-tests failed and not where to look. Cure: a line with the path under a running or failed row in `--once`, and the path
in the log's head. It must go through `field`/`clean`, for display only.

**W52.** A fresh worktree, or one after `./arroyo clean`, has no `target/watch/release/aule-watch`. Someone starts `./arroyo check` (2 h 8 min
here), then `./arroyo watch`: "A build is running here, so the view cannot be built now. Try again when the build has ended." No view for two hours,
in the very case it is made for. After this merge every worktree begins so. Way round it today: `watch` from another worktree that has the view; it
lists every worktree. The message does not say so. Cures: say that; or start another worktree's program; or build with `rustc` directly (no cargo lock).

**W53.** "first to fail: host-tests   50 passed   4 not run   2 failed". The numbers are the check's steps. Next to host-tests they read as 50 tests
passed and 2 failed in host-tests, which is not so (3 of 3 failed in matrix `about`). Cure: "steps: 50 passed, ...".

**W54.** "Builds   0 running, 1 failed, ended early or gave no result today": one number for three things, in a list with commas. "0 failed, ended
early or gave no result" reads worse. Cure: "1 running. Today 1 did not pass."

**W55.** `_run_boot_none` is called from `qemu_run_sidecar` and before `x86_test_completion`. `kernel8-test` returns 4 before either when QEMU never
came up, and `test` ends by `set -e` when the builder fails. An empty log then stays where the base had none. Text and status are the same.

**W56.** See W43 below. Also: a source saved while cargo compiles is older than the `touch`, so the old view is kept until the next edit. View only.

## 1. The earlier findings

| # | state | where |
|---|---|---|
| W41 | closed, in the tests | writer.rs:14 `OWN` has `UNAOS_WATCH`; used in every place that starts the script. The switch in arroyo was right; the tests inherited it |
| W42 | closed, in the tests | writer.rs `cmd`: HUP and TERM set to default, beside INT and PIPE. arroyo was not at fault: an ignored signal is inherited |
| W43 | closed for this tree, small rest | run-watch.sh `stale`, `build_here` |
| W44 | closed for the verbs that print the sentence | arroyo:5237, 6211, 15416-15425; rest is W55 |
| W45 | closed | arroyo:15382 |
| W46 | closed | view.rs `took`: no time for a build that is gone or not known |
| W47 | closed | words.rs `TO_THE_CALLER`, `BUILDING_VIEW`, `VIEW_*`, `quiet` |
| W49 | closed | record.rs, a second `run` or `plan` counts as damage |
| W48, W50 | open, queued | QUEUE.md BUILDWATCH-GATELOG, BUILDWATCH-FULLDISK |

**W43.** Cargo now runs only when the program is missing or older than its source. The target folder is its own, so no build folder lock is shared.
The package cache lock is shared by all cargos of one user, so a cargo in another worktree, or one run with `UNAOS_WATCH=0`, can wait during
dependency resolution and print cargo's "Blocking" line. That is short, rare (once after a source change), and changes no status. Any two
worktrees do this to each other already. Acceptable. The person sees "Building the view. This can take a minute." and then nothing until the view;
`-q` hides cargo's progress.

## 2. The arroyo delta (four places)

- `_run_boot_none` always returns 0: the test list ends in `|| return 0`, the `rm` in `|| :`. Safe under `set -e`. The base has no pipefail.
- It removes a file only when it is empty, is the same file as the run's boot.log, and is not newer than when it was made. Opening with truncation sets
  the time anew, so a QEMU that started and said nothing keeps its empty log. A new test covers the three cases with a stand-in.
- With `UNAOS_WATCH=0`, no folder, or a record removed mid-run, `boot.made` is not found and nothing is done.
- `touch -r` and `rm -rf` in `_run_tidy` are silent and cannot fail the script.
- Disk full or read-only: every write to the record is under `2>/dev/null || :`. No change there in this round.
- Nothing stands between a step and its output. No new process stays behind.

## 3. The two reds of the whole check

- **host-tests.** handlers/matrix/tests/about.rs copies two files from audio_core/tests/vectors/, which audio_core/.gitignore:1 keeps out of git.
  Without them all three tests end in "No such file or directory". The test, matrix and unaos/libs/media are the same at the base. Red there too, by reading.
- **gate-deps.** tools/deps-audit/run.py --check compares each outside crate with the newest on crates.io. This branch adds no outside crate and does
  not touch the tool. Red there too, by reading; the count moves with crates.io, not with the branch.
- **This branch's suites.** The evidence says aule, aule-watch and aule_core ran before matrix and passed; that fits cargo's order by name. They are not
  among those that did not run. The suites after matrix in that line did not run, so that check says nothing of them. The branch changes none of their code.
- Not reached: test-roots, fc2, lba32, ledgers. check.txt has the first three rc=1 by themselves at an earlier commit, "in files this branch does not
  touch". ledger-check has never ended here (rc=124, gates-r5.txt).
- The check ran at e0dcac275. The tip differs from it in LEDGER.md and watch-check.txt only.

## 4. The views as a person reads them

- "3 of 56 steps ... in kernel-x86_64": three ended, the fourth runs. Clear and true.
- "9 of 56 steps ... in kernel-features, 54 of 98": clear. The bar says 1 of 8 after an hour, true by steps, not by time.
- "52 of 56", 50 + 2 = 52, 4 not run: the numbers agree. The placing is W53.
- Where the log is: not said, W51. Header: W54.

## 5. Outside unaos/arroyo, the two crates and docs

Cargo.lock, Cargo.toml (two members), README.md, unaos/scripts/check-roots.sh (one pattern), unaos/scripts/oneface.registry (five lines),
unaos/scripts/run-watch.sh (new). None of player.rs, keymap.rs, una-abi, xhci/mod.rs, quartzite, bandy, video/text.rs is in the diff.
Cargo.lock gains only aule-watch and aule_core. Nothing new comes from the network; the view is built with `--locked --offline`.

## 6. Merge with 48c6b64d5

`git merge-tree`: one conflicted file, docs/dev/LEDGER.md. Merge base c8dbf26a0. The trunk side changed SR2019 and added rows below it; the branch
added SR10700 at the same place. Take the trunk's rows, drop the branch's copy of SR2019, and add the SR10700 row.
unaos/arroyo: the trunk side did not touch it; the branch has +234/-35. Merges clean. The trunk side is otherwise handlers/aether and evidence.

## Not read, not tried

The parts of the branch before 4aec0cd66, except the writer block, view.rs, words.rs and main.rs; reader.rs, term.rs, log.rs, board.rs and model.rs only by
search or not at all. arroyo outside the block and the QEMU verbs named here. The README and handlers.md changes. No test, check or QEMU verb was run.
macOS, bash 3.2.
