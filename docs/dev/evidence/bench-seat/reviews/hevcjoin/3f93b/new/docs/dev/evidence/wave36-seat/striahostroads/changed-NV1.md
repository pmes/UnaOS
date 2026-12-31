# NOSEL-VERBS-ALL NV1 (SR1389): changed expectations and behaviour

Behaviour: none moves. The 39 rows are `Same` (no selection involved: `nosel` runs the arm as before) and the `Need` words
whose refusal is not `NoClip` (`refusal_note` changes only a `Need` + `NoClip` note), so every answer and every note is as it
was. Measured: the whole timeline_core and stria test binaries green on this tree (suites-NV1.md), with no host or core
expectation edited.

Test lines (timeline_core tests/nosel.rs only, by nv1.py):
- TABLE + 39 rows (211 -> 250), each the measured row of nosel-verbs-all.md (answer, timeline changed, nothing acted on);
- NOSEL_VERBS_ALL 78 -> 39 (the 39 given a kind removed, table order kept);
- new NOSEL_VERBS_ALL_KINDED (the 39, in the order given) read by the drift gate `strianosel_table_covers_keys_rows` beside
  keys ROWS and NOSEL_VERBS.

One deviation from design-NV.md, measured before building: `clips-to` moves from NV1 to NV2. Its row (Need) is reached
by the argument form too (`lookup` reads the first token), and `clips-to V2` with nothing selected refuses `NoClip`, so its
note gains the select sentence: handlers/stria/tests/nle.rs:24641 pins `"clips-to V2: no such clip"`. That is NV2's
category (note text), so NV1 is 39 rows and NV2 11.
