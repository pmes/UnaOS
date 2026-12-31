# The one H.265 decoder is in our tree

The part of UnaOS that plays H.265 video and opens iPhone photos existed twice. The bench made one from both, we checked it three times, and it
is now the one we use too. The films and photos we can test here work as before.

What you would notice:

- A very large phone photo, up to 200 million dots, now opens. It is shown at half its size. Before, it was refused.
- One bad moment in an H.265 film no longer has to end it. Stria keeps the last picture up and goes on.
- A small photo file made to do harm could crash whoever opened it. Now it opens like any other.
- When a photo needs more memory than there is, Facet says so in a plain sentence.
- Mirrored photos, colour profiles and HDR photos still look right. The bench's copy did not have those, so ours was kept.

Stria's full set of tests ran on this decoder for the first time: 1,901 passed. One failed, and it failed before as well: this machine lacks a font.

What is left:

1. Only H.265 keeps to the new memory limit so far. The other video formats join when the bench's work on them comes over.
2. Two readers of 3D files still have their own limits. Moving them is a small job of its own.
3. The official H.265 test films are not on this machine, so they were not run. Nothing was started on real hardware.

Nothing is needed from you.
