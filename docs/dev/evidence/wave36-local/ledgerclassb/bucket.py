#!/usr/bin/env python3
# bucket.py — count GATE-LEDGER RED findings by class. Usage: python3 bucket.py <gate-output.txt>
# Reads only the lines between "GATE-LEDGER: RED" and the next "GATE-" header.
import re, sys, collections
CLASSES = [
    ("sha-not-on-track", r"is not an ancestor of any track head"),
    ("sha-missing", r"which is not a commit in this repo"),
    ("evidence-path-missing", r"evidence path .* does not exist"),
    ("absence-no-enumeration", r"asserts an absence"),
    ("status-vocab", r"status|STATUS"),
    ("owner", r"OWNER|owner"),
    ("field-count", r"has \d+ fields, header has"),
    ("queue-citation-to-nothing", r"exists in no ledger file"),
    ("duplicate-id", r"duplicate|appears \d+ times|twice"),
    ("log-no-boot-anchor", r"BOOT ANCHOR|boot anchor"),
    ("rulings", r"RULINGS"),
]
inred = False
c = collections.Counter(); per = collections.defaultdict(collections.Counter); other = []
for l in open(sys.argv[1], errors="replace"):
    if l.startswith("GATE-LEDGER: RED"):
        inred = True; continue
    if inred and re.match(r"^[A-Z][A-Z-]+:", l):
        break
    if not inred or not l.strip():
        continue
    f = l.strip().split(":")[0]
    for name, rx in CLASSES:
        if re.search(rx, l):
            c[name] += 1; per[name][f] += 1; break
    else:
        c["other"] += 1; per["other"][f] += 1; other.append(l.rstrip()[:200])
print(f"total {sum(c.values())}")
for k, v in c.most_common():
    print(f"{v:5d} {k}  " + "  ".join(f"{x.split('/')[-1]}={n}" for x, n in per[k].most_common()))
for o in other[:40]:
    print("  other:", o)
