#!/usr/bin/env bash
# GENETFS gate — PATHAUTH3 R2.7 (LEDGER SR10269). The Pi's HTTP `/fs` routes (arch/aarch64/genet.rs) read files
# with no principal; they compile only under the `genet_fsroute` feature, armed by UNAOS_GENET_FSROUTE. No image
# line may carry that knob: red (exit 1) when any image-line env file under the scripts directory (or the directory
# given as $1) exports or sets UNAOS_GENET_FSROUTE, naming the file and line.
dir="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
rc=0
n=0
for f in "$dir"/image-line*.env; do
    [ -e "$f" ] || continue
    n=$((n + 1))
    hits=$(awk '!/^[[:space:]]*#/ && index($0, "UNAOS_GENET_FSROUTE") { print FILENAME ":" FNR ": " $0 }' "$f")
    if [ -n "$hits" ]; then
        echo "❌ genetfs gate: an image line arms the principal-free /fs routes (QUEUE GENETFS):"
        echo "$hits"
        rc=1
    fi
done
if [ "$n" -eq 0 ]; then
    echo "❌ genetfs gate: no image-line*.env under $dir (control: the gate read nothing)"
    exit 1
fi
[ "$rc" -eq 0 ] && echo "✅ genetfs gate: ${n} image lines, none arms UNAOS_GENET_FSROUTE"
exit "$rc"
