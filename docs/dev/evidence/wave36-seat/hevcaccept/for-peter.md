# The two H.265 decoders are one, and it is good enough to take

There were two copies of the part of UnaOS that plays H.265 video and opens iPhone photos. The bench made one from both. We checked it against ours.

- Ordinary video comes out the same as before, to the last dot. We damaged small test videos 6.6 million ways: it never crashed, hung or ran past its memory.
- It keeps the safety limits ours had. One differs by a hair, and the larger memory allowance was agreed.
- It also decodes recorded computer screens in a newer form of H.265. The bench says all of its test videos pass. We do not have those files here, so we could not check that.

Three things to fix:

1. A video file built to do harm can keep the player busy for over a minute with less than a megabyte. Ours has the same fault, less badly. The cure is small.
2. The bench's photo code is older than ours. It has to be merged with care, or mirrored photos would stop opening and some colours would be wrong.
3. A badly made screen recording can show a wrong patch in the picture. It cannot read anything it should not.

Nothing is needed from you.
