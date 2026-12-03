#!/usr/bin/env python3
"""LEDGERROWS class 1: duplicate SR ids in docs/dev/LEDGER.md. Keyed on row CONTENT, never line numbers.
(a) SR118 twice, two arcs: SUITES (minted fbafac134) keeps SR118; AETHERPERF (minted later, 0e5b0ebaa) is
    renumbered SR10251 (the highest SR id on any local or origin ref is SR10250) and says `was SR118 (duplicate
    of SUITES)`; the two ledger rows that cite `AETHERPERF (SR118)` (SR130, SR132) are pointed at SR10251.
(b) one arc repeated: every id keeps ONE row (the fuller); a byte-identical repeat line is removed; where the
    copies differ, the fact only the other copy had is folded into the kept row first (FOLD below).
usage: dedup.py docs/dev/LEDGER.md"""
import sys, re, collections
p = sys.argv[1]; L = open(p).read().split("\n")
NEW = "SR10251"
def cells(l): return [x.strip() for x in l.strip().strip("|").split("|")]
# (a) SR118
aeth = [i for i, l in enumerate(L) if l.startswith("| SR118 | **AETHERPERF")]
suit = [i for i, l in enumerate(L) if l.startswith("| SR118 | **SUITES")]
assert len(aeth) == 1 and len(suit) == 1, (aeth, suit)
L[aeth[0]] = L[aeth[0]].replace("| SR118 | **AETHERPERF", f"| {NEW} | was SR118 (duplicate of SUITES, which keeps SR118). **AETHERPERF", 1)
n_cite = 0
for i, l in enumerate(L):
    if l.startswith("| SR130 |") or l.startswith("| SR132 |"):
        k = l.count("AETHERPERF (SR118)") + l.count("SR118 (AETHERPERF)"); assert k >= 1, l[:40]
        L[i] = l.replace("AETHERPERF (SR118)", f"AETHERPERF ({NEW}, was SR118)").replace("SR118 (AETHERPERF)", f"{NEW} (AETHERPERF, was SR118)"); n_cite += k
print(f"SR118: AETHERPERF -> {NEW}; {n_cite} ledger citation(s) repointed")
# (b) folds: (id, text in the KEPT row's evidence cell to append after, appended text)
FOLD = {
  "SR699": ("from the shared dir)", "; before the trunk merge the same run counted 79 tests in 11 targets and `cargo build -p nle` was rc 101 on that stale sibling (stria saw 15 Config fields, the tree has 17)"),
  "SR1089": ("inside row 8 ExplicitRdpcm_B_BBC_2, no red seen, rows 8 on unverdicted (HEVC-REXT-NEXT-RED)", "; an earlier run of that loop went no further than row 1 (under 1 GB free, the later RExt zips unfetched)"),
  "SR865": ("--test nle 122 passed 0 failed", "; before that merge `cargo test -p stria --lib striaaudioscrub` 3 passed, the `nleplayaudio_` and `nle2c_` tests unchanged"),
}
KEEP_MARK = {  # which copy is kept, by a phrase only that copy holds
  "SR699": "and trunk de4e66489 (H264ENCTWOPASS SR698) merged",
  "SR1089": "after the seat freed disk",
  "SR838": "110 filtered after the trunk merge (108 before)",
  "SR857": "18 after the trunk merge (the trunk's SR825 witness test)",
  "SR865": "after the merge of the local trunk ref",
}
rows = collections.defaultdict(list)
for i, l in enumerate(L):
    m = re.match(r"\| (SR[0-9]+) \|", l)
    if m: rows[m.group(1)].append(i)
drop = set(); table = []
for rid, idx in sorted(rows.items(), key=lambda kv: kv[1][0]):
    if len(idx) < 2: continue
    texts = [L[i] for i in idx]
    if len(set(texts)) == 1:
        keep = idx[0]; drop.update(idx[1:])
        table.append((rid, f"identical x{len(idx)}", keep + 1, [i + 1 for i in idx[1:]], "none (byte-identical)"))
        continue
    mark = KEEP_MARK[rid]
    kept = [i for i in idx if mark in L[i]]; assert len(kept) == 1, rid
    keep = kept[0]; others = [i for i in idx if i != keep]
    folded = "none (the kept row holds every fact of the other)"
    if rid in FOLD:
        anchor, add = FOLD[rid]; assert L[keep].count(anchor) == 1, (rid, anchor)
        L[keep] = L[keep].replace(anchor, anchor + add); folded = add.strip("; ")
    drop.update(others)
    table.append((rid, "same arc, copies differ", keep + 1, [i + 1 for i in others], folded))
for t in table: print("DUP", t[0], "|", t[1], "| kept line", t[2], "| removed line(s)", t[3], "| folded:", t[4][:120])
out = [l for i, l in enumerate(L) if i not in drop]
open(p, "w").write("\n".join(out)); print(f"removed {len(drop)} repeat line(s); {len(L)} -> {len(out)} lines")
