# SR1421 — how far a study's peak can be trusted (fea_core `peak_trust`)

FEA-PEAK-ESTIMATE, commit 1 of 4, branch exec-rmbp-vugstudy. The design is in design.md, with its MEASURE conditions
C1 to C8 below. The measure-step logs are measure-*.txt. They come from a probe that was never committed, run in
release with the load under 6. The proof is fea_core tests/peak_trust.rs.

## The measure step (release; levels halve h and double the segments per quarter turn)

Reference for the true error: Lamé, the exact 233.33 MPa. Kirsch, Heywood's 303.2 MPa (a fit, about ±1 %). The lug, its
own h 1.25 / 16 level, 302.425 MPa.

Columns:
- B, `peak_gap`: (recovered peak − reported peak) / reported peak.
- C, the patch gap: the largest |recovered − reported| von Mises on the elements around the peak, over the peak.
- local: the peak with its face refined to half size, the rejected candidate.

| fixture | h / q | DOF | peak MPa | true error | B | C | local |
|---|---|---|---|---|---|---|---|
| Lamé | 10 / 2 | 315 | 247.038 | 5.87 % | 6.10 % ✓ | 6.89 % ✓ | −4.15 % |
| Lamé | 5 / 4 | 1,530 | 234.549 | 0.521 % | 2.60 % ✓ | 2.07 % ✓ | −0.34 % |
| Lamé | 2.5 / 8 | 9,558 | 233.870 | 0.230 % | 0.25 % ✓ | 1.83 % ✓ | −0.11 % |
| Lamé | 1.25 / 16 | 66,453 | 233.713 | 0.163 % | 0.034 % ✗ | 0.223 % ✓ | −0.11 % |
| Kirsch | 20 / 2 | 2,484 | 253.169 | 16.5 % | 10.9 % ✗ | 11.2 % ✗ | +17.7 % |
| Kirsch | 10 / 4 | 8,361 | 291.852 | 3.74 % | 4.77 % ✓ | 4.97 % ✓ | +6.1 % |
| Kirsch | 5 / 8 | 31,941 | 306.768 | 1.18 % | 1.11 % ✗ | 1.85 % ✓ | +0.6 % (623 s) |
| lug | 10 / 2 | 2,115 | 268.894 | 11.1 % | 9.1 % ✗ | 20.8 % ✓ | 0 |
| lug | 5 / 4 | 6,246 | 298.587 | 1.27 % | 2.9 % ✓ | 4.8 % ✓ | 0 |
| lug | 2.5 / 8 | 18,270 | 302.331 | 0.031 % | 0.53 % ✓ | 1.65 % ✓ | 0 |
| lug | 1.25 / 16 | 104,505 | 302.425 | (the reference) | | 0.93 % | 0 |
| round-hole bar, general road, grade 1.6 | 10 / 2 | 11,028 | 84.02 | no reference | | | |
| round-hole bar | 5 / 4 | 53,580 | 88.92 | no reference | −1.0 % | 4.7 % | |

Kirsch h 2.5 was killed for want of memory. The L-bracket's h 1.25 level, or the round-hole bar's (the batch ran both),
took the machine down: it rebooted. Neither is re-run, and no test solves anything near them (C3).

## The figures with a companion (the same study at 2h and q / 2)

A is Richardson with p 2 and r the MEASURED ratio of (V / N)^(1/3). This is SR1335's `extrapolate` as `peak_trust` calls
it, so A is larger than the design's table, which used the nominal r 2. D is |peak − companion's peak| / peak.
E = max(A, C).

Dev profile unless marked; tests/peak_trust.rs printed these.

| fixture | level / companion | r | A | C | D | E | true error | E covers | D covers |
|---|---|---|---|---|---|---|---|---|---|
| Lamé | 5 / 10 | 1.898 | 2.047 % | 2.068 % | 5.325 % | 2.068 % | 0.521 % | ✓ | ✓ |
| Lamé | 2.5 / 5 | 1.971 | 0.101 % ✗ | 1.827 % | 0.290 % | 1.827 % | 0.230 % | ✓ | ✓ |
| Lamé | 1.25 / 2.5 (measure step) | about 2 | at most 0.097 % ✗ | 0.223 % | 0.067 % ✗ | 0.223 % | 0.163 % | ✓ | ✗ |
| Kirsch | 10 / 20 | 1.531 | 9.868 % | 4.967 % | 13.254 % | 9.868 % | 3.743 % | ✓ | ✓ |
| Kirsch | 5 / 10 (release, `#[ignore]`) | 1.581 | 3.245 % | 1.853 % | 4.863 % | 3.245 % | 1.177 % | ✓ | ✓ |
| lug | 5 / 10 | 1.473 | 8.502 % | 4.782 % | 9.945 % | 8.502 % | 1.269 % | ✓ | ✓ |
| lug | 2.5 / 5 | 1.453 | 1.116 % | 1.654 % | 1.238 % | 1.654 % | 0.031 % | ✓ | ✓ |

At Lamé h 1.25, A ≤ D / (r² − 1) with r ≥ 1.3, so A ≤ 0.097 %: a miss whatever the ratio.

Coverage of the true error, per figure:

| figure | covers | misses |
|---|---|---|
| C | 9 of 10 levels | Kirsch h 20 |
| B | 7 of 10 | |
| D | 6 of 7 | Lamé h 1.25 |
| A | 5 of 7 | Lamé h 2.5 and 1.25 |
| E | 7 of 7 levels that have a companion | Kirsch h 20 has none |

The coverage test asserts exactly Lamé h 5 and 2.5, Kirsch h 10 (h 5 `#[ignore]`) and the lug h 5 and 2.5. Its doc
comment names the levels it does not claim (C2).

## The inside-corner threshold (C5): 180 + 20 degrees

Meshes only, at the coarsest arcs the mesher makes (2 per quarter turn, 45 degrees per element edge).

| mesh | elements | largest concave angle, quadratic normals (the rule's) | the same from flat corner facets | edges past 200 |
|---|---|---|---|---|
| Lamé h 10 q 2 | 36 | 181.612 | 225.000 | 0 |
| Kirsch h 20 q 2 | 363 | 181.612 | 225.000 | 0 |
| lug h 10 q 2 | 291 | 181.612 | 225.000 | 0 |
| round-hole bar h 10 q 2 (general) | 2,239 | 181.261 | 221.012 | 0 |
| L-bracket rounded r 5, h 5 q 2 | 1,140 | 181.612 | 225.000 | 0 |
| L-bracket sharp, h 5 | 1,170 | 270.000 | 270.000 | 2 (both at the corner) |

The flat facets would fire on every hole at 225, so the rule reads the quadratic normals. The margin is 18.4 degrees
above the largest curved reading and 70 below the sharp corner.

## The growth rule: p ≤ 0.5 does not converge

Three levels each, peaks and sizes pinned from the measure step.

| fixture | peaks (finest first) | sizes (mm) | observed p | fires |
|---|---|---|---|---|
| L-bracket | 58.09, 40.45, 34.26 | 1.0813, 2.1106, 4.3679 | −1.500 | yes |
| Lamé | 233.870, 234.549, 247.038 | 1.0774, 2.1237, 4.0302 | 4.415 | no |
| Kirsch | 306.768, 291.852, 253.169 | 1.5685, 2.4793, 3.7952 | 2.157 | no |
| lug | 302.331, 298.587, 268.894 | 0.9233, 1.3410, 1.9754 | 5.445 | no |

## Singular peaks said in words, with no number

- The sharp L-bracket at h 5 fires InsideCorner at (10, 10, 2.5), 270 degrees, with or without its h 10 companion. One
  sentence: "the highest stress is at a sharp inside corner, where the stress grows as the mesh is refined; it is not a
  reliable number: round the corner or read the stress a little away from it".
- The clamped cantilever at h 10 fires Held. One sentence, no digit.
- Lamé, Kirsch and the lug fire nothing at every asserted level.

## Each test: the largest solve, and its dev time (C3)

| test | largest DOF solved | dev time |
|---|---|---|
| the_estimate_covers_lame_at_h5_and_h2_5 | 9,558 | 15.6 s (the test about 17 s) |
| the_estimate_covers_kirsch_at_h10 | 8,361 | 7.9 s (the test 8.6 s) |
| the_estimate_covers_the_lug_at_h5_and_h2_5 | 18,270 | 22.0 s (the test about 29 s) |
| the_sharp_inside_corner_is_said_in_words_with_no_number | 6,900 | 3.0 s |
| the_clamped_root_is_said_in_words_with_no_number | 819 | 0.07 s |
| the inside-corner threshold, the growth rule, the words | no solve; meshes up to 2,239 elements | |
| the_estimate_covers_kirsch_at_h5 (`#[ignore]`) | 31,941 | over 60 s in dev; release 1.2 s |

The whole file takes 58.7 s single-threaded in dev. Every solve is below the 104,505 DOF that the measure step ran
safely in release.

## Go-reds (sr1421-gored-*.txt), each run by name and reverted

- **c-off** (E = A only): the_estimate_covers_lame fails at h 2.5 ("E 0.001006 covers the true error 0.002299").
- **corner-off** (the inside-corner rule disabled): the_sharp_inside_corner fails; the singular is no longer
  InsideCorner.
- **growth-off** (threshold −2): the_growth_rule fails ("bracket: p −1.5002 against 0.5").
- **threshold-low** (INSIDE_CORNER_DEG 1): the_inside_corner_rule fails on Lamé's bore ("181.612 degrees").

## MEASURE conditions as applied

- **C1.** PeakTrust carries A (`richardson`), C (`patch_gap`) and D (`changed`) separately, with E (`estimate`). The
  sentences are built only in fea_core `PeakTrust::sentences`:
  - "within" figures are rounded up, "changed by" to nearest;
  - "at most", "bound" and "accurate" are never used (asserted);
  - the size ratio is stated as measured ("elements on average 1.97 times as large"), not "twice".
- **C2.** The misses above are recorded; the coverage test names the levels it does not claim.
- **C3.** The table above. The L-bracket's three levels are pinned constants, and the pure `grows` is tested on them.
- **C5.** The threshold table above, with the rounded-corner fixture.
- **C4, C6, C7, C8.** doc_core: SR1428 / SR1429.
