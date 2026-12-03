#!/usr/bin/env python3
"""LEDGERROWS class 3: docs/dev/LEDGER.md rows whose status cell does not BEGIN with the enum.
Header: id | item | affects | owner | flies-on | status | evidence / source.
(1) SHIFTED rows (the author's enum word sits in another column): the column order is RESTORED so each cell holds
    what its header says; each row's layout is ASSERTED before it is moved, and every token of the old row
    (parentheses and separators stripped) is asserted present in the new row: no text lost.
(2) the rest: the enum word is prefixed and the old cell kept after ` — `: `fixed-unflown` when the row says the arc
    is built and host-tested on an executor branch with no flight (`done`, `fixed (host)`, `landed on exec-...`,
    `INTER DONE`); `open` when the row names failing tests. usage: statusfix.py <LEDGER.md>"""
import sys, re
ENUM = ("open", "fixed-unflown", "flown", "landed", "dropped")
OPEN = {"SR9837": "open: the row names failing tests (21 / 71 / 18 failed)",
        "SR10073": "open: the row names failing tests (rc=101 on four targets, 82-84 failing names)"}
E = "SR873 SR945 SR987 SR9055 SR9061 SR9087 SR9105".split()        # owner `rmbp (fixed-unflown)`
F = "SR1182 SR1189 SR1203 SR1207".split()                           # owner `rmbp (<cargo test ...>)`, enum in col 6
ABCD = "SR9364 SR9376 SR9397 SR10133 SR9144 SR9174 SR9196 SR9936 SR9269 SR9947 SR9095 SR9133".split()  # enum in col 4
def j(*xs): return "; ".join(x for x in xs if x and x != "—")
def shift(rid, c):
    i, it, a, o, fo, st, ev = c
    if rid in E:
        assert o == "rmbp (fixed-unflown)" and fo.startswith("owed") and re.fullmatch(r"[A-Z0-9]+", st), rid
        return [i, it, a, "rmbp", "—", "fixed-unflown", j(ev, fo, st)], \
            "E restored: owner `rmbp (fixed-unflown)` -> owner `rmbp`, status `fixed-unflown`; flies-on `—` (none written); evidence = test text; owed list; arc name"
    if rid in F:
        m = re.fullmatch(r"rmbp \((cargo test .*)\)", o)
        assert m and fo.startswith("owed") and st.startswith("handlers.md") and ev == "fixed-unflown", rid
        return [i, it, a, "rmbp", m.group(1), "fixed-unflown", j(fo, st)], \
            "F restored: the cargo commands that score it -> flies-on; owner `rmbp`; status from col 6; evidence = owed list; blueprint line"
    if rid in ABCD:
        assert re.match(r"fixed-unflown\b", fo) and o.startswith("rmbp"), rid
        return [i, it, a, o, "—", fo, j(st, ev)], \
            "A-D restored: enum cell (col 4) -> status; flies-on `—` (none written); evidence = cols 5 and 6 joined"
    return None, None
def toks(s): return {t.strip("();,") for t in s.split()} - {""}
p = sys.argv[1]; L = open(p).read().split("\n"); n = 0
for k, l in enumerate(L):
    if not l.startswith("| S"): continue
    c = [x.strip() for x in l.strip().strip("|").split("|")]
    if len(c) != 7: continue
    st = re.sub(r"[*_`]", "", c[5]).strip()
    head = re.split(r"\s+—|,|\s+\(|\s+/|\s+until|\s+—", st)[0].strip().lower()
    if head in ENUM: continue
    rid = re.match(r"(S[A-Z]*[0-9]+)", c[0]).group(1)
    new, why = shift(rid, c)
    if new is None:
        if rid in OPEN: word, why = "open", OPEN[rid]
        elif re.match(r"(?:done\b|fixed \(host\)|landed on exec-|INTER DONE\b)", st):
            word, why = "fixed-unflown", "prefixed fixed-unflown: built and host-tested on an executor branch, no flight; old text kept"
        else: print("UNDECIDED", rid, st[:80]); continue
        new = c[:5] + [f"{word} — {c[5]}", c[6]]
    lost = toks(" ".join(c)) - toks(" ".join(new))
    assert len(new) == 7 and not lost, (rid, sorted(lost)[:5])
    L[k] = "| " + " | ".join(new) + " |"; n += 1
    print(f"STATUS {rid}: {why}")
open(p, "w").write("\n".join(L)); print(f"{n} row(s) repaired")
