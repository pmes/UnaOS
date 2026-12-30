# BUILDWATCH: every sentence a person reads

From `unaos/libs/sys/aule_core/src/words.rs` and the key sheet in `keys.rs`, for the owner to read. `{…}` is filled in; `…` repeats the words before it. Not yet approved.

| sentence or word | where it shows |
|---|---|
| Builds / Keys / What failed / Steps | titles |
| {n} running now, {n} went wrong today | first line of the list; the second number is failed, stopped, gone and no result. Was: "{n} running, {n} failed, ended early or gave no result today" |
| No builds found. A build shows up here when it starts, unless its record is turned off. | the list is empty |
| Showing the newest {n} of {n} builds. | under a list that is cut |
| {n} more build is there, but you may not read it. / {n} more builds are there, but you may not read them. | under the list, when a record is refused |
| Enter opens a build   l its live log   ? keys   q quit | last line of the list |
| Enter or l opens the log   Esc back   ? keys | last line of a build |
| f first error   n next   N previous   Esc back   ? keys | last line of a log |
| Esc back | last line of the key sheet |
| running / passed / passed in part / incomplete / stopped / failed / no result / gone / not known / cannot be read | the state of a build |
| passed / failed / cut off / no result / not run / running / not started yet / did not finish | the state of a step |
| time not known | in place of a time, when no clock can tell |
| {n} s / {n} min / {n} h {n} min; 14:02 / 12-28 14:02; {n} B, KB, MB | times and sizes |
| {n} of {n} steps | beside the bar: steps done of steps planned |
| ended {t} / since {t} / started {t} | row of a build that is over / that runs / that never said its end |
| {n} passed   {n} not run   {n} failed | row of a red build; a build's screen; a step with results |
| {n} without a result / {n} not started yet | after those counts on a build's screen |
| started {t}, {t} so far / started {t}, took {t} / started {t} (it is gone, or not known) | a build's screen, second line |
| features: {list} | a build's screen, when it was built with features |
| + | after the commit |
| + after the commit: files had been changed since that commit. | a build's screen, when the + is there |
| first to fail: {step}   steps: {n} passed   {n} not run   {n} failed | row of a build with a red step |
| live log: {path} | `--once`, under a build that runs; in the live view the path alone, under the log's title |
| log of {step}, which failed: {path} | `--once`, under a build with a red step |
| its error output: {path} | the same, when that went to a file of its own |
| The path of this log has characters that cannot be shown here. | in place of a path |
| in {step} / it was in {step} | row of a running build / of one that was stopped or is gone |
| last time this took {t} | a running step, when an earlier build like this one passed it |
| no output for {t} / no output for {t}, last time this took {t} | a running step, after 60 seconds without output |
| tests not counted | a `cargo test` step |
| Some tests may have skipped themselves. This view cannot tell. | a build's screen, when there is such a step |
| Nothing failed, but {n} step or test was not run. / … steps or tests were not run. | passed in part |
| Nothing failed, but {n} line of the boot test's log speaks of something skipped. / … lines … speak … | passed in part |
| Nothing failed, but the tests of {n} step(s) were not counted, so some may not have run. | passed in part |
| Nothing failed, but the list of planned steps is missing from the record, so some may not have run. | passed in part |
| Nothing failed. This kind of build does not say what it skipped, so some of it may not have run. | passed in part: `battery`, `twoboot` and every other verb of one step that does not name its parts |
| The build says it passed, but {n} planned step(s) did not finish. It is not a pass. | incomplete |
| The build says it passed, but its record does not show it. It is not a pass. | incomplete, nothing else to name |
| {n} line of this record is damaged and left out. / {n} lines of this record are damaged and left out. | any build with damaged lines |
| So it cannot be called passed. | after the line above, when the build says it passed |
| This record is too long. Only its first part and its end are shown, so it cannot be called passed. | a record over 512 KB |
| This record is in a form this program does not know. A newer version may read it. | cannot be read |
| {step} failed (exit code {n}). / {step} failed. | failed; in the list What failed, beside the step's name, without it and without the full stop |
| {step} failed: {program} was not found. | failed, exit code 127 |
| {step} failed: a program it needs was not found. | failed, exit code 127, the program's name not known |
| {step} failed: a program it needs could not be started. | failed, exit code 126 |
| The build failed before its first step. / The build failed between two steps. | failed, no step red, open or ended with a code of its own |
| The build ended early, in {step}. It is not a pass. | stopped |
| The build ended early, before its first step. It is not a pass. / The build ended early, between two steps. It is not a pass. | stopped |
| The build is gone and did not say how it ended. It is not a pass. / … It was in {step}. It is not a pass. | gone |
| The build ended without a result. It is not a pass. | no result: the build itself said that all was well (exit code 0), and a step gave no result |
| Nothing new for {t}. It cannot be seen from here whether the build is still going. | not known; without its first sentence when no clock can tell |
| {n} line says that something was skipped / {n} lines say that something was skipped | a step with a boot log |
| {n} of {n} / {n} done | a running step with results of its own |
| {size}, {n} line that looks like an error / {n} lines that look like errors / more than {n} lines …, last output {t} ago | a log, second line |
| Reading the log: {size} of {size} | a log, while it is still searched for errors |
| l shows its other output | after the line below, for a step whose error output went to a file of its own |
| / error output | after the title of a log, when that is what is shown |
| showing new lines as they come | at the end of the log of a build that runs |
| this is the end of the log | at the end of the log of a build that is over |
| press End to go to the last line | scrolled up in a log |
| The log started over. This is the new one. | the log was emptied or replaced while it was open |
| (long line: {n} more characters) | after a line that is cut |
| Nothing in the log yet. / There is nothing in this log. | an empty log: the build runs / is over |
| The log has not been started yet. / This step did not run, so it has no log. | `l` on a step that has not begun: the build runs / is over |
| The output goes to the terminal where the build was started. No log is kept. | a build's screen, and `l` on such a step: it was started on a terminal |
| The output does not go to a file. No log is kept. | a build's screen, and `l` on such a step: its output went into a pipe or to /dev/null |
| This step keeps no log. | `l` on any other step without one |
| The log is not there any more. | the file is gone |
| This log is outside the build's folder and is not opened from here. | a link, or a name that is a path |
| The log cannot be opened: it is not a file. / … you may not read it. / … reading it failed. | refused |
| No line in this log looks like an error. / No line so far looks like an error. The log is still being read. | `f`, `n`, `N` |
| No line further down looks like an error. / No line further up looks like an error. | `n` / `N` |
| move / move by a page / go to the start, the end; in a log, End shows new lines as they come / in a log, see the rest of long lines / open / back / open the live log / first line that looks like an error / the next, the previous one / these keys / quit; the builds go on | the key sheet (keys.rs) |
| This is not a terminal. Try: ./arroyo watch --once | standard error, the program started without a terminal |
| Building the view. This can take a minute. | standard error, each time it is built (run-watch.sh) |
| The view could not be built. The builds themselves are not touched by this. | standard error, cargo could not build it (run-watch.sh) |
| This is the last one that was built. | after the sentence before, when an earlier view is there |
| Builds   {n} running in this tree | first line of the short form, which run-watch.sh prints while the view must not be built |
| This is the short form, for this tree only. For the full view, run ./arroyo watch again when no build is running here. | its last line |
| This view was built from older source. It is built anew the next time ./arroyo watch starts while no build is running here. | standard error, the view is older than its source while a build of this tree runs |
