# hevcaccept5: exec-hevchold at f4fc79fb1 (the core's join sha asked for)

Written as it was found. Harness: five-*.txt (n5 = f4fc79fb1, n4 = 40b0fd397, n0 = 6d0a670f3). A film ends where gneiss_pal's
adapter of that commit would give an error up. H.264 comes under the same rule in this range (SR10966, SR10967, SR11080).

## (3) the shape set at both commits (diff.txt, bound.txt)
- 337,764 inputs (133,644 HEVC, 204,120 H.264) on 105 films of 2 to 40 pictures: every single tear, every seek, six kinds of marks,
  two roads. Whole films: the same pictures. No input ends earlier than at 40b0fd397. No picture is wrong now that was not before.
- REGRESSION, H.264 with long refreshes: past 600 pictures between a loss and the named picture the film ENDS; 40b0fd397 played
  those to the end. One reference lost before the point: 120 numbers of 5 pictures: ends at 1235 of 1920; 60 of 10: at 1230 of
  1920; 120 of 10: at 1870 of 3840. With NOTHING damaged, a seek to the point of 120 numbers of 10: 0 shown, ends at 2376 of
  3840 (40b0fd397: 1650 right and 910 wrong, to the end).
- S1 seen: gaps allowed, the reference just before a point missing: 11, 13, 15 counted (refresh of 3, 5, 7) against 3, 5, 7
  where gaps are not allowed. 40b0fd397 lost none and showed 3, 5, 6 wrong pictures, 0 counted.

## (2) ways to a wrong picture at f4fc79fb1 (ways.txt, hunt-single.txt)
- The high of 897d1b830 is cured by my films: with only entries marked, 28 of my HEVC tears showed it there, 0 here.
- The builder's shape (sets alone, their picture missing, before a marked CRA / I with a recovery point) shows: 3 of 3, both codecs.
- S2 shows: 5 of 5 IDRs, both codecs, 0 counted, where the P right before is marked too.
- NOT IN THEIR ACCOUNT, H.264, older (worse at 40b0fd397): (a) an undamaged film of open groups, entered or sought at an I
  picture whose frame_num is 1 (or 0): no gap is filled before it, so the leading B takes the I for both its references and is
  shown wrong, 0 counted; 5 of 20 I pictures with 4-bit numbers, 1 of 20 with 8 (40b0fd397: 20 of 20).
  (b) gaps allowed, a reference picture missing before a B: `ref_lists` drops the gap's frame, the B is made of what is left:
  12 of 15 wrong, 3 with 0 counted (40b0fd397: 15 of 15, all 0 counted).
## (5) suites at f4fc79fb1: suite.txt
## (4) 2,806,864 mutated films, 0 panics (mutate.txt). Closed at f4fc79fb1; hevcaccept6 goes on at 3f93b4c09.
