The bench's Linux layer, as it stands on their branch today, no longer refuses anything that a build of our kernel asks for. We ran the whole
build on an ordinary Linux machine that answers as their code would, and the kernel that came out is the same, byte for byte.

A file edited right after a build is now built again. Before, the old program could stay without a word.

This is not yet a build on UnaOS itself. Two things that this test cannot show remain: the speed of the disk, which the bench reports as the weak
point, and memory. By their code all Linux programs together get half of the free memory, not all of it. That is enough on the 16 GB MacBook Pro.
