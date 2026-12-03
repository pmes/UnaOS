#!/usr/bin/env python3
"""LEDGERROWS class 4: docs/dev/RULINGS.md status cells. Header: id | date | heard by | quote (verbatim) | applies to
| status | superseded-by. No quote cell changes by one character (asserted). `standing` -> `live` for rulings in force
that no row amends (R97 and R101, which later rows AMEND, are left: the header does not say an amended ruling stays live); shifted rows get their shape back with every
displaced word kept in `applies to`; truncated rows gain the missing cells. usage: rulingsfix.py <RULINGS.md>"""
import sys, re, hashlib
p = sys.argv[1]; L = open(p).read().split("\n"); log = []
def row(c): return "| " + " | ".join(c) + " |"
for i, l in enumerate(L):
    m = re.match(r"\| (R[0-9]+) ", l)
    if not m: continue
    rid = m.group(1); c = [x.strip() for x in l.strip().strip("|").split("|")]
    q_before = None; new = None
    if rid in ("R87", "R95", "R98", "R99", "R100"):  # R97, R101 left: the header does not say an amended ruling stays live
        assert len(c) == 7 and c[5] == "standing"; q_before = c[3]; c[5] = "live"; new = c; why = "standing -> live"
    elif rid == "R102":
        assert len(c) == 7 and c[4] == "cloud seat"; q_before = c[2]
        new = [c[0], c[1], c[4], c[2], f"{c[3]} ({c[5]})", "live", c[6]]; why = "heard-by restored to column 3; the note moved into applies to; live"
    elif rid == "R109":
        assert len(c) == 6 and c[4].startswith("live — "); q_before = c[3]
        new = [c[0], c[1], c[2], c[3], c[4][len("live — "):], "live", c[5]]; why = "the missing applies-to cell takes the status cell's tail; live"
    elif rid == "R110":
        assert len(c) == 7 and c[5].startswith("live — "); q_before = c[3]
        c[4] = f"{c[4]} — {c[5][len('live — '):]}"; c[5] = "live"; new = c; why = "status tail moved into applies to; live"
    elif rid in ("R114", "R115", "R116", "R117", "R118", "R127"):
        assert len(c) == 8 and c[5] == "bench seat" and c[7] == "—"; q_before = c[3]
        extra = "bench seat" + (f"; {c[6]}" if c[6] != "—" else "")
        new = [c[0], c[1], c[2], c[3], f"{c[4]} ({extra})", "live", "—"]; why = "the extra cells (`bench seat`, source) folded into applies to; live"
    elif rid == "R131":
        assert len(c) == 4; q_before = c[3]; new = c + ["—", "live", "—"]; why = "truncated row: applies-to `—`, live, superseded-by `—` added"
    elif rid in ("R132", "R133"):
        assert len(c) == 5; q_before = c[3]; new = c + ["live", "—"]; why = "truncated row: live and superseded-by `—` added"
    else:
        continue
    qi = 3
    assert new[qi] == q_before, f"{rid}: quote changed"
    h = hashlib.sha256(q_before.encode()).hexdigest()[:16]; h2 = hashlib.sha256(new[qi].encode()).hexdigest()[:16]
    L[i] = row(new); log.append(f"RULING {rid}: {why} | quote sha256 before={h} after={h2} equal={h == h2}")
open(p, "w").write("\n".join(L)); print("\n".join(log)); print(f"{len(log)} row(s)")
