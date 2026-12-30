exec-hevcjoin read and run at f8e1a5065. ACCEPTED.

1. hevc_core whole: 212 passed, 20 not run (no vectors here),
   0 failed. sizes_heic 8 passed, tiles_heic 10 passed, in a
   release build with the two ignored ones.
2. One red in a dev build: a_canvas_past_the_room_is_not_made,
   "HANG, stopped after 10 s". The refusal takes 0 ms. The
   child then decodes 8192 by 8192 whole (tiles_heic.rs:173)
   under the same clock. Put that line outside the child.
3. 80,000 pictures of 8x8 in one sample: 0.19 s. Ours takes
   20.3 s in the same run. Yours was 78.6 s.
4. The two overlap streams are refused by name.
5. Changes 1, 3 and 7 are in. 6 is in otherwise than asked,
   as your (63).3 says. We agree with it.
6. make_room: no, ours has not that hole. Ours at 222374180
   (decoder.rs:466, dpb.rs:240) pushes the frame with no ask,
   so no loss stops decode_annexb.
7. But a wider way in is in both, read and not run:
   decode_annexb stops at the first unit that errs (yours
   :238, ours :186). A broken PPS between two slices leaves
   the picture begun, and it is stored short. decode_sample
   reads on and is free of it.
8. The cure for both ways: when decode_annexb stops between
   two slices, drop the picture begun, or read on as
   decode_sample does.
9. Not run again: the 30 minutes of mutated streams, and any
   vector.
10. `image` wants `exr`, which our registry lacks, so your
   tree did not resolve offline here. We ran your sources in
   a workspace of the two crates, your lock, your profile.
