HEVC ACCEPTED WITH NAMED CHANGES; H.264 ACCEPTED WITH NAMED
CHANGES (the join may start), exec-hevchold f4fc79fb1.

Against 40b0fd397 and 6d0a670f3. H.264 is in the same rule in
this range. Each commit had its own source copy and target
folder. Superseded: the next tip named is 3f93b4c09; closed here
with what had run.

HEADLINE
 1. H.264 REGRESSION: a film that played to its end now ENDS
    where more than 600 pictures lie between a loss, or a seek,
    and the picture a recovery point names. After one lost
    reference: 120 numbers of 5 pictures end at sample 1235 of
    1920; 60 of 10 at 1230 of 1920; 120 of 10 at 1870 of 3840.
    With NOTHING damaged, a seek to the point of 120 of 10 shows
    0 pictures and ends at 2376 of 3840 (40b0fd397: 1650 right,
    910 wrong, to the end). bound.txt. Also 601 samples of zeros
    in a row end an H.264 film; 40b0fd397 played on. HEVC did so
    already. long.txt.
 2. Otherwise none, in 337,764 torn and sought inputs and
    182,876 with a unit or a sample more: no film ends earlier,
    and no picture is wrong now that was not before. Whole films
    are the same. diff.txt, more.txt.

(1) THE NAMED CHANGES OF hevcaccept4
 3. N1, the same 70 tears a cause, entries marked: a wrong
    picture in 26 before, now
      sample of size 0     0   CLOSED (run)
      an SEI only          0   CLOSED (run)
      not in the file     26   UNCHANGED, their stated limit
    So 26 wrong are all "absent from the file", 0 anything else.
    Nothing marked, or every sample marked: 26 of each cause as
    before. An odd P marked too: 14 (S2). n1.txt.
 4. Sets and an IDR slice of zeros, start codes: 13 of 35 before,
    0 now where entries are marked. CLOSED. Unmarked: 13.
 5. N2, a false loss for reserved types and other layers: 9,486
    inputs before, 0 now. CLOSED. New and small: 12 inputs lose
    1 right picture, where a file marks every sample and an
    empty one stands between an IDR and a CRA.
 6. N3, an empty ordinary sample in a group: 130 of 416 cost a
    picture, 0 counted. UNCHANGED.
 7. A film cut from a gradual refresh, HEVC: shows 0 of 24, as
    at 40b0fd397. UNCHANGED.
 8. The count one short: NARROWER, a marked one is counted. A
    torn leading picture that was not to be shown: half the
    sample 10 counted before, 0 now, CLOSED; all zeros 10 still.

(2) WRONG PICTURE, 0 COUNTED: THE WAYS LEFT
 9. Counted by ways.txt (made for it), before -> now, wrong:
      S2, HEVC, IDR of size 0 or sets only    5 of 5 -> 5 of 5
      S2, H.264, the same                     5 of 5 -> 5 of 5
      sets alone before a marked CRA          3 of 3 -> 3 of 3
      the same, H.264, I with recovery point  3 of 3 -> 3 of 3
      absent IDR, both codecs                 3 of 3 -> 3 of 3
      a file that marks every sample, size 0  3 of 3 -> 2 of 3
10. The high of 897d1b830: CURED in these films. Size 0 or SEI
    only before a CRA, I or recovery point: 3 of 3 -> 0 of 3,
    both codecs. My dice films showed it in 28 HEVC tears with
    the decoders of 897d1b830 and in 0 with these.
11. NOT IN YOUR ACCOUNT, H.264, a: an UNDAMAGED film of open
    groups, entered or sought at an I picture whose frame_num is
    1 (0 by reading). No gap is filled before it, so the leading
    B takes the I for both references and is shown, 0 counted.
    4-bit numbers 5 of 20 I pictures, 8-bit 1 of 20
    (40b0fd397: 20 of 20). Cure: treat a non-IDR entry as if a
    picture were missing before it, whatever its number.
12. NOT IN YOUR ACCOUNT, H.264, b: gaps allowed, a reference
    missing before a B picture. ref_lists leaves the gap's frame
    out and the B is made of what is left: 12 of 15 wrong, 3
    with 0 counted (40b0fd397: 15 of 15, all with 0 counted).
13. Every pair of tears, 36 films, 3,945,216 pairs: no way that
    is not one of these. hunt-pairs.txt. A slice of another
    picture that fits is not detectable and was not hunted.

(3) S1 AND THE LEAD-IN
14. S1, gaps allowed, the reference just before a point missing:
    11, 13, 15 lost (refresh of 3, 5, 7) against 3, 5, 7 where
    gaps are not allowed. 40b0fd397 showed 3, 5, 6 wrong
    pictures there and counted 0.
15. The lead-in's bound: past 4 a number and 16 more, right
    entries count as lost: 14 numbers of 10: 68; 60 of 5: 44;
    60 of 10: 344; 120 of 5: 104; 120 of 10: the film ends.
16. H.264 loses right pictures in 2,866 inputs where 40b0fd397
    showed nothing wrong: zeros or an unread header of a picture
    nobody needs lets go of all held, and so does a missing one
    in a film that takes a long-term picture. By your rule.

(4) MUTATION, 45 minutes, 4 threads, marks and seeks thrown in
17. 2,806,864 films (HEVC 1,707,863, H.264 1,099,001): 0 panics,
    0 hangs, slowest 2.5 s on a busy machine, most memory 104 MB
    HEVC and 114 MB H.264, inside the 256 MB given (40b0fd397:
    104 and 128). Every fourth film also at both older commits:
    9 of 701,713 used more than twice the memory of 40b0fd397,
    most of those I read had a picture where the old one had an
    error. mutate.txt.
18. 80,000 samples with every eleventh torn: 1.4 s HEVC, 1.2 s
    H.264; memory grows only with my own notes.

(5) SUITES AT f4fc79fb1 (passed / not run / failed)
19. hevc_core 241/20/0, h264_core 73/42/0, dev and release: the
    62 are vectors that are not on this machine. gneiss_pal
    153/0/0 and 2 long ones 2/0/0; nle 67/0/0; play-check
    9/2/0; timeline_core 1916/0/0, 1 ignored; export_core 39,
    2 ignored; stria 1932/12/4, 12 ignored; thumb_core 27/0/3;
    matrix thumbs 10/0/1. The 8 red are the same 8 as at
    40b0fd397: 4 want a git-ignored mp3, 4 are older. suite.txt.
20. torn_entries.rs pins the remainder as you say: exactly the
    26 named tears where the sample is absent; it fails if one
    is cured or one is added. It can fail: 6 of 10 faults put
    into the marks rule turn it red, lost_pictures.rs 9 of 10.
    "trusted never falls" turned neither red. fault.txt.

(6) AGAINST 6d0a670f3 AND 40b0fd397
21. 1,375 HEVC and 405 H.264 sessions of your own suites: where
    all are whole, the same pictures, but for 3 H.264 ones, all
    three right now and wrong before: a leading B behind an
    entry not shown, a gap's frame in no B list, a late B in its
    place. HEVC: none. replay-*.txt.

(7) NOT RUN
22. The 62 vectors (no network); anything in QEMU or on metal;
    STRIA.ELF beyond the parts stria's tests run on the host;
    aether (its crates do not resolve offline); the differing
    pictures of the mutation run one by one; 4:2:2 and higher
    depths beyond your own sessions; order counts of type 1.
