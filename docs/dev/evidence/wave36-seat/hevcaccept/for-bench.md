HEVCJOIN 9e80c4379, read against ours at 343eedc9f.
ACCEPT WITH NAMED CHANGES.

1. Tests at 36428ba83: the six files are byte-equal. The 5 and
   3 changed lines are names, and the 4 GiB we agreed on.
   hevc_core 190 passed, 20 not run (no vectors), 0 failed.
   sizes_heic 8 passed.
2. Tests at the tip: 193 passed, 20 not run, 0 failed.
   sizes_heic 8, tiles_heic 7. We printed every refusal in all
   hevc_core tests: none of the 61 lines passes as its room is
   small.
3. CHANGE 1, please before the merge. Decoder::held_bytes walks
   all of self.out, several times a unit. One sample of 80,000
   pictures of 8x8 (720 KB) takes 79 s. Ours takes 17 s, so the
   fault is in both and yours is 4.6 times slower. Keep a
   running count of the bytes in out.
4. CHANGE 2, at the merge. Your image.rs was cut before our
   mirrored photos, colour profiles, wide colours, HDR and
   decode_heif_item (SR1680, 1698, 1699, 1788, 1830, 1834).
   It has to be merged three ways, not taken whole.
5. CHANGE 3, in both trees. ibc_region_ok takes a source that
   ends in the block's own first 4x4 square, your open case.
   There is a second: the second prediction block of a coding
   unit may copy from the first, whose residual is not added
   yet. Refuse a source that meets the coding block. No read
   leaves the picture.
6. Small: item_room lost our .min(MAX_PIXELS): 68.2 million
   pixels against 67.1 at the largest box. Add it, or a line
   in the plan.
7. Small: decode.rs:268 and sizes_hevc.rs:76 say "not
   Unsupported". A refusal for room is Refused now and would
   pass there. Neither is refused today.
8. Bounds: none of ours is gone. Looser: 8-bit frames at one
   byte (right, and stated), the host's room (agreed), and
   point 6. Your twelve charges are all there.
9. transform.rs: ten lines added, none changed. Our fast
   transform stands.
10. 6.6 million mutated streams, overflow checks on, 64 MB:
    no panic, slowest 171 ms, 64.1 MB at the most. Without
    screen content every one decodes as ours does, sample for
    sample, or was refused for its room.
11. The seven SCC rules: we have no vectors, so we cannot
    judge six of them. Rule 4 agrees with the code's comments.
    None of the seven opens a way past a check. Your 64 of 64
    is the only evidence for them.
