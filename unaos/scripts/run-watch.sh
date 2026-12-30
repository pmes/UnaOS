#!/usr/bin/env bash
# run-watch.sh <unaos dir> [--once] — `./arroyo watch` (BUILDWATCH): builds the small terminal reader and runs it.
#
# The program that is there is started as it is, when nothing of its source is newer. cargo runs only when it is missing or older, and
# never while a build of this tree goes on: all cargos of one user share a lock, and that build would wait and say so in its output.
# Its own target folder: with the shared one cargo would wait for the very build a person wants to look at.
# The terminal is put back HERE as well as in the program: a signal ends the program without its last lines, and a shell trap
# still runs. `--once` prints the list and always exits 0: it reports, it does not judge.
U="$1"; shift
once=0; for a in "$@"; do [ "$a" != --once ] || once=1; done
[ -t 0 ] && [ -t 1 ] || once=1
BIN="$U/target/watch/release/aule-watch"
build_here() { # does a build of this tree go on? One with UNAOS_WATCH=0 left no record and is not seen
    local r pid
    for r in "$U"/target/runs/*/record; do
        [ -f "$r" ] && ! awk -F'\t' '$1=="end"{f=1} END{exit !f}' "$r" || continue
        pid="$(awk -F'\t' '$1=="run"{for(i=4;i<=NF;i++) if($i ~ /^pid=[0-9]+$/) print substr($i,5); exit}' "$r")"
        [ -n "$pid" ] || continue
        case "$(ps -o args= -p "$pid" 2>/dev/null)" in *arroyo*) return 0 ;; esac
    done
    return 1
}
stale() { [ ! -x "$BIN" ] || [ -n "$(find "$U/libs/sys/aule_core" "$U/../tools/aule-watch" -name 'tests*' -prune -o -type f -newer "$BIN" -print 2>/dev/null)" ]; }
if stale; then
    if build_here; then
        if [ -x "$BIN" ]; then echo "A build is running here, so the view is not built anew now. This is the last one that was built." >&2
        else echo "A build is running here, so the view cannot be built now. Try again when the build has ended." >&2; [ "$once" = 1 ] && exit 0; exit 1; fi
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
