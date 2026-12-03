#!/usr/bin/env python3
# statusshape.py — shape-only repairs of rmbp-ledger status cells the gate cannot read (LEDGERCLASSB task 4).
# usage: statusshape.py <mode> <rmbp-ledger.md> <red-findings.txt>
#   mode flownsep : status `flown boot N (...)...`  -> `flown — boot N (...)...`   (the enum word is already the
#                   author's head word; the gate's head split needs a separator after it; only ` —` is inserted)
#   mode unflown  : status `built-unflown — ...` / `done-unflown — ...` -> `fixed-unflown — built-unflown — ...`
#                   (the gate's one -unflown word prefixed, the author's word and text kept). SKIPPED and printed:
#                   a cell that also says flown / flew / refuted / landed later in its text, because then which
#                   status is current is a judgment about hardware, not a shape.
# Only rows named by the gate's own `does not begin with` finding are touched; every new line is asserted to be the
# old line with text inserted and nothing removed.
import re, sys
mode, path, reds = sys.argv[1], sys.argv[2], sys.argv[3]
targets = {}
for l in open(reds):
    m = re.search(r"rmbp-ledger\.md:(\d+): (B\d+) status `", l)
    if m and "does not begin with" in l:
        targets[int(m.group(1))] = m.group(2)
L = open(path).read().split("\n")
n = 0
for ln, rid in sorted(targets.items()):
    old = L[ln - 1]
    c = old.split("|")
    assert c[1].strip() == rid, (ln, rid, c[1])
    st = c[5]
    if mode == "flownsep":
        m = re.match(r"^(\s*)flown (boot \d+ \()", st)
        if not m: continue
        new_st = m.group(1) + "flown — " + st[len(m.group(1)) + len("flown "):]
    elif mode == "unflown":
        m = re.match(r"^(\s*)(built|done)-unflown — ", st)
        if not m: continue
        rest = st[m.end():]
        if re.search(r"\b(flown|flew|refuted|landed)\b", rest, re.I):
            print(f"SKIP {rid} line {ln}: cell also says {sorted(set(x.lower() for x in re.findall(r'(?i)\b(?:flown|flew|refuted|landed)\b', rest)))}")
            continue
        new_st = m.group(1) + "fixed-unflown — " + st[len(m.group(1)):]
    else:
        sys.exit("mode?")
    c[5] = new_st
    new = "|".join(c)
    # nothing removed: old is a subsequence of new and only the status cell differs
    it = iter(new); assert all(ch in it for ch in old), rid
    assert new.split("|")[:5] == old.split("|")[:5] and new.split("|")[6:] == old.split("|")[6:], rid
    L[ln - 1] = new; n += 1
    print(f"FIX {rid} line {ln}: `{st.strip()[:24]}` -> `{new_st.strip()[:40]}`")
open(path, "w").write("\n".join(L))
print(f"{n} row(s) changed")
