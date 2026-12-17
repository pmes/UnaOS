# LEDGER-TWO-ROWS (SR1512) — two rows' form, measured

Base: 72627c11f (the united line). Command: `bash unaos/scripts/ledger-check.sh > log 2>&1; echo rc=$?`, run from the repo root.

Before (72627c11f): `GATE-LEDGER: RED — 2962 finding(s) across 5 file(s), 3927 rows`. The two findings this arc owns:

    docs/dev/LEDGER.md:2317: SR1457 status `built, golden-equal; C2 NOT met: awaitin` does not begin with one of open · fixed-unflown · flown · landed · dropped
    docs/dev/LEDGER.md:2366: SR1463 has 8 fields, header has 7 (+1) — a literal PIPE character inside a cell splits the row, and a backslash does NOT save it — reword it

The change (form only, no word of either row's content changed):

- SR1457 status cell: `built, golden-equal; …` becomes `fixed-unflown — built, golden-equal; …` (the status word the
  header's enum requires, then the row's own text).
- SR1463 item cell: `` `maps` takes 3..=8 -> 1|2; `` becomes `` `maps` takes 3..=8 -> {1,2}; ``.

After (this commit, with the SR1512 row and this file): RED 2960, neither SR1457 nor SR1463 named; the rest of the
finding list is unchanged line for line (diffed with the line numbers stripped).
