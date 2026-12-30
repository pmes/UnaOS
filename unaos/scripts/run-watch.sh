#!/usr/bin/env bash
# run-watch.sh <unaos dir> [--once] — `./arroyo watch` (BUILDWATCH): builds the small terminal reader and runs it.
#
# The program that is there is started as it is, when nothing of its source is newer. cargo runs only when it is missing or older, and
# never while a build of this tree goes on: all cargos of one user share a lock, and that build would wait and say so in its output.
# Then the older program is started, and with none there this script itself prints the short form of `--once`, from the record.
# Its own target folder: with the shared one cargo would wait for the very build a person wants to look at.
# The terminal is put back HERE as well as in the program: a signal ends the program without its last lines, and a shell trap
# still runs. `--once` prints the list and always exits 0: it reports, it does not judge.
U="$1"; shift
once=0; for a in "$@"; do [ "$a" != --once ] || once=1; done
[ -t 0 ] && [ -t 1 ] || once=1
BIN="$U/target/watch/release/aule-watch"
running_here() { # the folders of this tree's builds that go on. One with UNAOS_WATCH=0 left no record and is not seen
    local r pid
    for r in "$U"/target/runs/*/record; do
        [ -f "$r" ] && ! awk -F'\t' '$1=="end"{f=1} END{exit !f}' "$r" || continue
        pid="$(awk -F'\t' '$1=="run"{for(i=4;i<=NF;i++) if($i ~ /^pid=[0-9]+$/) print substr($i,5); exit}' "$r")"
        [ -n "$pid" ] || continue
        case "$(ps -o args= -p "$pid" 2>/dev/null)" in *arroyo*) echo "${r%/record}" ;; esac
    done
}
# THE SHORT FORM, for the time in which the program must not be built: the builds that go on in this tree, each in the words and columns of
# `--once` (aule_core/src/words.rs; a test in tools/aule-watch/tests/writer.rs holds the two together). It calls no build passed or failed:
# that rule is the core's alone. awk reads the record; bash looks where the log is.
short_form() { # <run folder>...
    local d; echo "Builds   $# running in this tree"
    for d in "$@"; do
        local what a b c up=""
        read -r up _ 2>/dev/null < /proc/uptime || :
        while IFS=$'\037' read -r what a b c; do
            case "$what" in
                row) # <start, unix s> <the columns before the clock's> <the remark after it>
                    printf '%s%-19s %s\n' "$b" "since $(clock "$a")" "$c" ;;
                live|red|err) # <words before the path> <log's name> <where the text went instead>
                    where "$d" "$what" "$a" "$b" "$c" ;;
            esac
        done < <(LC_ALL=C awk -F'\t' -v now="$(date +%s)" -v up="$up" -v tree="$(basename "$(cd "$U/.." && pwd)")" "$READ" "$d/record")
    done
}
clock() { # <unix s>   14:02, or 12-28 14:02 for another day than today
    local at day
    at="$(date -d "@$1" '+%m-%d %H:%M' 2>/dev/null || date -r "$1" '+%m-%d %H:%M' 2>/dev/null)"; day="$(date +%m-%d)"
    echo "${at#"$day "}"
}
where() { # <run folder> <kind> <words> <log's name> <went>
    local p say=""
    case "$4" in
        "") case "$5" in terminal) say="The output goes to the terminal where the build was started. No log is kept." ;; caller) say="The output does not go to a file. No log is kept." ;; *) say="This step keeps no log." ;; esac ;;
        .*|*[!A-Za-z0-9._+-]*) say="This log is outside the build's folder and is not opened from here." ;;
        *)  p="$1/$4"
            if [ ! -f "$p" ]; then say="The log is not there any more."
            else
                [ ! -L "$p" ] || case "$(readlink "$p")" in *[!\ -~]*) ;; /*) p="$(readlink "$p")" ;; esac
                case "$p" in *[!A-Za-z0-9/._+,@%=:-]*) p="'${p//\'/\'\\\'\'}'" ;; esac
            fi ;;
    esac
    if [ -n "$say" ]; then [ "$2" != live ] || set -- "$1" "$2" ""; printf '    %s%s\n' "$3" "$say"; else printf '    %s%s\n' "$3" "$p"; fi
}
READ='
function v(k,  i) { for (i = 4; i < NF; i++) if (index($i, k "=") == 1) return shown(substr($i, length(k) + 2)); return "" }
function shown(s) { gsub(/[^ -~]/, "?", s); return s }
function col(s, n) { return length(s) > n ? substr(s, 1, n) " " : sprintf("%-" n "s ", s) }
function time(s) { return s < 60 ? int(s) " s" : s < 3600 ? int(s / 60) " min" : s % 3600 < 60 ? int(s / 3600) " h" : int(s / 3600) " h " int(s % 3600 / 60) " min" }
function out(a, b, c, d) { printf "%s\037%s\037%s\037%s\n", a, b, c, d }
function logs(what, words, s) {
    if (log_[s] == "" && err[s] == "" && went[s] == "") log_[s] = whole
    if (log_[s] != "") { out(what, words, log_[s], ""); if (err[s] != "") out("err", "its error output: ", err[s], "") }
    else out(what, words, err[s], went[s])
}
$NF != "." { next }
$1 == "run" { asked = verb = v("verb"); if (v("args") != "") verb = verb " " v("args"); branch = v("branch"); sha = v("sha") (v("dirty") == 1 ? "+" : ""); at = $2 + 0; began = $3 }
$1 == "plan" { n = split(v("steps"), p, ","); for (i = 1; i <= n; i++) if (!(p[i] in known)) { known[p[i]]; planned++ } }
$1 == "output" && whole == "" { whole = v("log") }
$1 == "step" { s = v("name"); if (!(s in known)) { known[s]; planned++ } if (!(s in ended)) order[++steps] = s; delete ended[s]; delete verdict[s]
    open[s] = ++turn; log_[s] = v("log"); err[s] = v("err"); went[s] = v("out"); of[s] = v("of"); results[s] = 0; bad[s] = "" }
$1 == "log" { s = v("name"); log_[s] = v("log") }
$1 == "result" { s = v("step"); results[s]++; if (v("v") == "fail" && bad[s] == "") { bad[s] = v("name"); badlog[s] = v("log") } }
$1 == "step-end" { s = v("name"); delete open[s]; ended[s]; verdict[s] = v("v") }
END {
    for (s in open) if (open[s] > last) { last = open[s]; now_in = s }
    for (i = 1; i <= steps; i++) { s = order[i]; if (s in ended) done++
        if (verdict[s] == "fail" || bad[s] != "") { failed++; if (red == "") red = s } else if (verdict[s] == "pass") passed++; else if (verdict[s] == "notrun") not_run++ }
    if (branch == "" || branch == "-" || branch == "HEAD") branch = shown(tree)
    if (planned > 1) { full = int(done * 8 / planned); bar = substr("########", 1, full) substr("--------", 1, 8 - full); bar = "[" bar "] " done + 0 " of " planned " steps" }
    spent = (up != "" && began != "-" && up >= began) ? up - began : now - at
    name = red (bad[red] != "" ? ": " bad[red] : "")
    if (red != "") more = "first to fail: " name (planned > 1 ? "   steps: " passed + 0 " passed   " not_run + 0 " not run   " failed + 0 " failed" : "")
    else if (now_in != "" && now_in != asked) more = "in " now_in
    if (red == "" && now_in != "" && of[now_in] > 0) more = more (more == "" ? "" : ", ") results[now_in] " of " of[now_in]
    out("row", at, col(verb, 14) col(branch, 24) col(sha, 9) col("running", 14) col(bar, 25) col(time(spent), 14), more)
    if (now_in != "") logs("live", "live log: ", now_in)
    if (red != "") { if (bad[red] != "" && badlog[red] != "") out("red", "log of " name ", which failed: ", badlog[red], ""); else logs("red", "log of " name ", which failed: ", red) }
}'
stale() { [ ! -x "$BIN" ] || [ -n "$(find "$U/libs/sys/aule_core" "$U/../tools/aule-watch" -name 'tests*' -prune -o -type f -newer "$BIN" -print 2>/dev/null)" ]; }
if stale; then
    here=(); while IFS= read -r d; do here+=("$d"); done < <(running_here)
    if [ "${#here[@]}" -gt 0 ]; then
        if [ -x "$BIN" ]; then echo "This view was built from older source. It is built anew the next time ./arroyo watch starts while no build is running here." >&2
        else
            short_form "${here[@]}"
            echo "This is the short form, for this tree only. For the full view, run ./arroyo watch again when no build is running here."
            exit 0
        fi
    else
        echo "Building the view. This can take a minute." >&2
        # --locked --offline: to look at a build changes no file of the tree and asks no server.
        if (cd "$U/.." && cargo build -q --locked --offline --release -p aule-watch --target-dir "$U/target/watch") >&2; then
            touch "$BIN"   # cargo leaves it alone when what is newer does not change it
        else
            echo "The view could not be built. The builds themselves are not touched by this." >&2
            [ -x "$BIN" ] || { [ "$once" = 1 ] && exit 0; exit 1; }
            echo "This is the last one that was built." >&2
        fi
    fi
fi
if [ "$once" = 1 ]; then "$BIN" --once "$U"; exit 0; fi

saved="$(stty -g 2>/dev/null)"
restore() { printf '\033[0m\033[?7h\033[?25h\033[?1049l'; [ -z "$saved" ] || stty "$saved" 2>/dev/null; }
stop() { trap '' INT TERM HUP; kill "$pid" 2>/dev/null; wait "$pid" 2>/dev/null; restore; trap - EXIT; exit "$1"; }
pid=""
trap 'stop 130' INT; trap 'stop 143' TERM; trap 'stop 129' HUP; trap restore EXIT
"$BIN" "$U" <&0 &      # in the background, so that a signal to this script is acted on at once and not when the program ends
pid=$!
rc=0; wait "$pid" || rc=$?
exit "$rc"
