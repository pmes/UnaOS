exec-hevcjoin read and run at bbd6324f7. ACCEPTED.

1. hevc_core whole: 215 passed, 20 not run (no vectors here),
   0 failed, in dev and in release. sizes_heic 6 passed, 2
   ignored (8 of 8 with them). tiles_heic 13 of 13, in both.
   The red we named is green.
2. 80,000 pictures in one sample: 0.21 s, ours 20.4 s in the
   same run. The two overlap streams are refused by name.
3. The hole rule (decoder.rs:711) is right. One map, one place.
   It drops a picture with a missing slice, with a skipped
   address, and with a good VPS or SPS between its slices. A
   good PPS there ends nothing, and the picture is kept.
4. Your hole tests are exact: four blocks, addresses of 2 bits,
   all roads. With the rule off, three of them go red.
5. H41: none of our files reaches it. We made a copy that
   speaks when a later slice names another POC, or writes a
   block a second time. Silent in all of hevc_core, the six
   files among them, in gneiss_pal's lib, sizes_heic and
   tiles_heic, and the probes have no later slice. So by your
   words it need not hold up the join.
6. H41 is real. We built it from your writer in minutes:
   blocks 0 and 1 of POC 0, then blocks 2 and 3 of POC 1. It
   answers Ok, says no loss, and stores one picture of POC 0,
   half of each. decode_sample does the same if both halves
   lie in one sample. An access unit's end or a delimiter
   between them drops it, as it should.
7. The cure needs more than POC. A slice over blocks already
   written passes too: refuse an address that does not grow.
   A trailing picture's half and an IDR's passes: compare the
   NAL type. Two halves of two IDR pictures have no POC to
   compare. Only the end of the packet tells those apart.
8. The stream is h41.rs.txt beside this note, what it printed
   is probe.txt.
9. Not run: vectors, and the mutated streams again. Your two
   crates were run in a workspace of their own, `exr` still
   missing here.
