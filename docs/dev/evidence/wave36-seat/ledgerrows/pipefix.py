#!/usr/bin/env python3
"""LEDGERROWS class 2: rewrite literal pipes inside ledger cells. Inside a backtick span every `|` becomes the
gate's declared escape `¦` (ledger-check.sh SR11 NOTATION: "a pipe as `¦`"); the few prose pipes outside
backticks are rewritten by the explicit PROSE table below (words or `¦`). A row is written only if it then has
exactly the header's cell count; otherwise it is reported and left unchanged. usage: pipefix.py <file> <line>..."""
import sys, re
PROSE = [  # (exact old text, new text) for pipes outside backticks, each checked to occur in its row
    ("mean |Δ| 2.2", "mean abs(Δ) 2.2"),
    ("a stray ` (ST273) ||||||| 3506cc47` diff3 marker", "a stray ` (ST273) ¦¦¦¦¦¦¦ 3506cc47` diff3 marker"),
    ("compose=<0|1> via=<who>", "compose=<0¦1> via=<who>"),  # B704: the row holds an odd number of backticks
]
def fix_row(row, ncols):
    body = row.strip()
    assert body.startswith("|") and body.endswith("|")
    inner = body[1:-1]
    for old, new in PROSE:
        if old in inner: inner = inner.replace(old, new)
    if inner.count("`") % 2:   # unpaired backtick: spans cannot be trusted, PROSE table only
        return "|" + inner + "|", len(inner.split("|"))
    # backtick spans
    out = []; i = 0
    while i < len(inner):
        if inner[i] == "`":
            j = inner.find("`", i + 1)
            if j < 0: out.append(inner[i:]); break
            out.append(inner[i:j+1].replace("|", "¦")); i = j + 1
        else:
            out.append(inner[i]); i += 1
    inner = "".join(out)
    cells = inner.split("|")
    return "|" + inner + "|", len(cells)
path = sys.argv[1]; lines = open(path).read().split("\n")
hdr = None
for ln in map(int, sys.argv[2:]):
    # header: nearest preceding '| id |' line
    k = ln - 1
    while not lines[k].startswith("| id |"): k -= 1
    ncols = len(lines[k].strip().strip("|").split("|"))
    new, n = fix_row(lines[ln-1], ncols)
    if n == ncols:
        lines[ln-1] = new; print(f"{path}:{ln} fixed -> {n} cells")
    else:
        print(f"{path}:{ln} NOT FIXED: {n} cells after rewrite, header {ncols}")
open(path, "w").write("\n".join(lines))
