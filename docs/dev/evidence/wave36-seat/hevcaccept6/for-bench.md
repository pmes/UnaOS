NOT ACCEPTED, HEVC and H.264 both, exec-hevchold 3f93b4c09:
undamaged films show less than at 6d0a670f3, or end.

The bar, one command (about a minute, no network), at the root:
  bash docs/dev/evidence/wave36-seat/hevcaccept6/bar/bar.sh.txt
  <sha>   (on one line). Last line at 3f93b4c09:
  "sound films where the tip shows less than 6d0a670f3: 46;
   wrong picture shown and not counted at the tip: 235"
Run at four commits (bar/out-<sha>.txt), inputs:
              less  wrong, 0 counted  short  ends early
  6d0a670f3      0        7691         3475     4495
  40b0fd397     28        5438         3503     4505
  f4fc79fb1     39         259          286       40
  3f93b4c09     46         235          300       54

HOW TO READ IT
 1. 12,363 sound inputs (nothing damaged: whole, begun at or
    sought to a sample) and 694 damaged. A picture counts as
    shown if it is right AND the stream promises it: from an
    IDR, a CRA or I (not its leading ones), or the picture a
    recovery point names. 6d0a670f3 also shows the lead-in of a
    refresh, wrong ones too; a good tip withholds that. Counted
    bluntly, any picture, 6d0a670f3 shows more in 6,751 inputs:
    that number cannot reach 0 without showing wrong ones.
 2. "Short" is the stricter line: inputs where the tip lacks
    promised pictures, whatever 6d0a670f3 shows. M1 needs it:
    6d0a670f3 shows 0 there itself.

THE FOUR FINDINGS, all REPRODUCED with my own films
 3. H1. 980 pictures, gaps allowed, a number left out before
    each point, a point every 8 over 12 numbers, sought: 0
    shown, 616 lost, ENDS. 6d0a670f3 and 40b0fd397: 972, 3 of
    them wrong. f4fc79fb1: 961. Without the gap: 960 here. One
    lost reference with the gap: 15 of 980 shown, ENDS.
 4. H2. HEVC, recovery points and one IDR: begun at or sought to
    a point 0 shown, in all 6 films; ENDS where more than 600
    follow. 6d0a670f3 shows all (120 over 128: 256, 91 wrong
    ones while it refreshes). The same at 40b0fd397 and
    f4fc79fb1.
 5. H3. An IDR every 700 or 1500, sought mid-group: 0 shown,
    ENDS after 601, both codecs. 6d0a670f3: 1350, 3 wrong. One
    lost picture: 5 of 1400 shown, ENDS; 6d0a670f3 1399, 3
    wrong. f4fc79fb1 the same as here; 40b0fd397 the same in
    HEVC, and as 6d0a670f3 in H.264.
 6. M1. H.264, 640 pictures, a point every 8 over 3, begun at
    the fourth picture: 0 shown, ENDS, at all four commits. Also
    with the first picture's header unread. By a seek it plays:
    629 of 637.

(a)-(g) OF THE JOB
 7. (a) My 14 refresh shapes, 6 roads each: none ends (11 ended
    at f4fc79fb1). 120 of 5 after a loss: 1315 right, 604
    counted. The seek at 120 of 10: 1360, 0 counted. Cured.
 8. (b) S1 cured: 3, 5, 7 counted (11, 13, 15), 0 wrong. The
    cure brought H1.
 9. (c) S2: 5 of 5 IDRs before, now 1 of 5, both codecs: the
    first, where no unmarked picture was seen yet. The price: a
    file that marks some P pictures loses right ones at an empty
    marked sample: 405 of 362,652 inputs, 1,392 pictures.
10. (d) My 10 faults in HEVC's and 12 in H.264's rules: all red
    (at f4fc79fb1 one was green). Their 13 I have not seen.
11. (e) Confirmed, and wider: no slack at all before the first
    point is read (points 650 apart, loss in the first stretch).
    From my knowledge, not run: x264 with intra refresh puts a
    point each 250 pictures by default, so it does not end. The
    IDR shape is common: recorded calls and game streams, which
    ask for an IDR only when needed, and x264 with no key frame
    limit. Broadcast, phones and discs stay under 300.
12. (f) The count on the bus equals the decoder's in 240 of 240
    films of 30 pictures, 179 with a loss, never falling.
13. (g) The cores here: hevc_core 243/20/0, h264_core 83/42/0
    (passed / not run / failed). The vectors are not on this
    machine, so 64/64 and 29 are not checked, nor which 3 fail.

WRONG PICTURES, 0 COUNTED, at 3f93b4c09 (235 inputs)
14. 176 H.264, NOTHING DAMAGED, not in your account, older: an
    open group entered at an I picture with frame_num 0 or 1; no
    gap is filled, so its leading B takes the I for both sides.
    38: the sample not in the file (HEVC 26 of the 70 as before,
    all of that cause). 9 more: a missing reference before a B
    with gaps allowed (ref_lists drops the gap's frame).
    6: sets alone before a CRA or I. 6: S2.
15. The high of 897d1b830: 0, still cured.

NOT RUN: mutation at 3f93b4c09 (2,806,864 films at f4fc79fb1, 0
panics); the crates above the cores but for (f); replay of your
suites' sessions; the 62 vectors; QEMU; metal.
