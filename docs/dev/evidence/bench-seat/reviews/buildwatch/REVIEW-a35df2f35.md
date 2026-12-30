# BUILDWATCH round 7, a9f028534..a35df2f35

By reading, by SHA. No build and no test was run. Two one-line shell probes, on text typed by hand, showed how `read` splits a field (W57)
and how bash 5.3 quotes a path (section 2).

## Verdict: YES. a35df2f35 may be pushed and may go into the trunk as it stands.

`unaos/arroyo` is not changed in this delta (the diff is empty). The short form is in `unaos/scripts/run-watch.sh`. No finding touches a build.
W57 and W58 are worth doing next. The merge with 48c6b64d5 has one conflict, docs/dev/LEDGER.md, as before.

## Findings

Lines are of unaos/scripts/run-watch.sh at a35df2f35 unless another file is named.

| # | severity | where | what |
|---|---|---|---|
| W57 | low | :72 `at = $2`, :34 | one field of the record reaches the terminal uncleaned |
| W58 | low to medium | :95-102 | a view that is only stale is no longer used beside a build |
| W59 | low | :20, :52-54 | the short form checks less than the program: which file, which process |
| W60 | low | :49, :100 | two sentences can mislead |
| W61 | low | tools/aule-watch/tests/writer.rs:523, :685 | gaps in the new tests |

**W57.** Every `key=value` goes through `shown`, which turns all but plain ASCII into `?`. The time, `$2` of the `run` line, does not. It is put into
the row before a `\037`. Case: `$2` is `1`, `\037`, then an escape sequence. `read` splits there, the sequence becomes `$b`, and `printf '%s'` sends it
to the terminal raw. arroyo never writes such a line (`_run_put` takes the time from the clock), so it needs a record made by hand in this tree.
Cure: `at = $2 + 0`. The same gap for the tree's folder name (`-v tree=`, used when the branch has no name): pass it through `shown`.

**W58.** Before, with a stale view and a build running, the last built view was started, and it said so. Now a person gets the short form and the
prompt: no live view, no other worktrees, no earlier builds, for as long as the build runs. One pull that touches aule_core or aule-watch is enough,
and a check takes about two hours. The task asked for this, so it is no error; but the old view reads the same record and refuses a form it does
not know. Suggestion: short form only when the view is missing; when it is stale, start the old one with the earlier sentence.

**W59.** Two cases, both only in what is shown.
- The caller's file was removed and another one made under its name. The program compares device and inode and says "The log is not there any more."
  The short form asks only `-f` and prints the path of the other file as the live log.
- `running_here` takes any process with that pid and "arroyo" in its arguments, an editor with the file open too. The program compares boot and start
  time. A killed build whose pid was used again would be listed as running. The check is old; what is new is that a row now rests on it.

**W60.**
- "The full view will be built when no build is running in this tree." reads as if it came by itself. Better: "This is the short form, for this tree
  only. For the full view, run ./arroyo watch again when no build is running here."
- "It was shown on the terminal where it was started. No log was kept." stands under a build that still runs, and "It" has nothing to point to. Better:
  "The output goes to the terminal where the build was started. No log is kept." For the pipe: "The output does not go to a file. No log is kept."

**W61.**
- `what_the_script_says_is_in_the_one_table` now lets any `echo` with a `$` pass, and never looked at `say="..."`. The new line-by-line test covers most
  of these, not "This step keeps no log." nor "This log is outside the build's folder ...".
- No test gives the short form a half-written last line, a spoiled time (W57) or a hostile step name.
- The test for exit 4 asked for "no result" and now asks for "failed". The old one matched the header's words. The row is wrong to a reader: it
  is no verdict, not a failure. Said openly and queued (BUILDWATCH-NOVERDICT).

## 1. The short form, point by point

- `eval`: none. `printf` formats are fixed text. Values are quoted. The awk program is a fixed string; the record is its input, never its code.
- `$(...)`, backticks, quotes in a step name: plain text, never run. Newline and tab: `_run_put` escapes them; a raw one ends the line or the field.
- Escape sequences: `?` in all named fields, except W57. In the log's real path: the link's own path in the run's folder is printed instead.
- A log name with `/`, a leading `.` or an odd character is refused before a path is made of it.
- Half-written last line: a line whose last field is not `.` is passed over.
- Huge record: awk reads it once from start to end, in memory by step. Slow at worst, no loop over it again. The program has a bound, this has none.
- bash 3.2: no associative array in bash (they are awk's), no `mapfile`, no `${v,,}`. The array is expanded only when it is not empty.
- `set -e`, `set -u`: neither is on in this script; `arroyo` starts it by `exec bash`. It ends with `exit 0`.
- Writes nothing, takes no lock, signals nobody, starts no cargo. The build is not touched.

## 2. The path

- Output to a file: the link's target, the caller's own file. A step with its own log: that log. True, but for W59.
- Terminal and pipe: said in words. Error output in a file of its own: a second line.
- A space or a quote in the path: in single quotes, a quote as `'\''`. Right under bash 5.3. bash 3.2 may treat the backslashes in that replacement
  otherwise; not settled here. It belongs under BUILDWATCH-MAC.
- The live view and `--once` use the same rule (`clean::pasted`), after the check of device and inode.

## 3. Normal build verbs

Not touched: `unaos/arroyo` has no line in the diff. `run-watch.sh` is started only by `watch`. The step's result and output cannot change by this delta.

## 4. The wording

"1 running now, 1 went wrong today", "live log:", "log of X, which failed:", "steps: 50 passed   4 not run   2 failed": plain and clear.
A build a person stopped by hand also counts as "went wrong"; acceptable. Unclear ones: W60.

## 5. The tests

Real. `the_short_form_says_what_the_program_says` runs the script beside a build that goes on (pipe, file, two files, terminal, a quoted name, a name with
an escape sequence) and compares line by line with the program, then six records made by hand. The core's new test covers each kind of place and sentence.
The reader's covers a link, a refused link, a missing file and an odd name.

## 6. The earlier findings

W51 closed. W52 closed. W53 closed. W54 closed. W55 and W56 open, queued.

## Not tried

macOS, bash 3.2, any verb of arroyo. The test counts in tests.txt are the branch's own.
