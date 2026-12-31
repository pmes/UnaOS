# The one H.265 decoder is in our tree

The part of UnaOS that plays H.265 video and opens iPhone photos existed twice. The bench made one from both, we checked it three times, and it
is now the one we use too. The films and photos we can test here work as before.

What you would notice:

- A very large phone photo, up to 200 million dots, now opens. It is shown at half its size. Before, it was refused.
- A packet of an H.265 film that is too heavy to decode no longer ends the film. Stria keeps the last picture up and goes on. A DAMAGED picture (a lost slice, a hole) is different: it is dropped and never shown, and the film stops there. Before the join such a film showed the hole and went on. The bench's tree does the same; whether a damaged picture should hold the last one, as a heavy packet does, is a decision still to be made. (Corrected 2026-12-31 after the bench's reader pointed out that the first wording promised more than the code does.)
- One small photo file made to do harm (SR2113, 437 bytes) could crash whoever opened it. Now it opens like any other. ANOTHER such file still can: our HEIF reader puts no limit on how many bytes a photo may ask for, so a small HEIC or AVIF can ask for tens of GB and end the program. The bench's reader has that limit and ours does not; it comes with the large join. (Added 2026-12-31 from the bench's review.)
- When a photo needs more memory than there is, Facet says so in a plain sentence.
- Mirrored photos, colour profiles and HDR photos still look right. The bench's copy did not have those, so ours was kept.

Stria's full set of tests ran on this decoder for the first time: 1,901 passed. One failed, and it failed before as well: this machine lacks a font.

What is left:

1. Only H.265 keeps to the new memory limit so far. The other video formats join when the bench's work on them comes over.
2. Two readers of 3D files still have their own limits. Moving them is a small job of its own.
3. The official H.265 test films are not on this machine, so they were not run. Nothing was started on real hardware.

Nothing is needed from you.
