# What changed for a person studying a part (vugmesh, wave 36)

**The screen names the thin wall so you can find it.** When a study says what its mesh will cost, or refuses a part whose
wall is too thin for the machine's limit, it used to name the wall's faces by an internal number ("[swept extrude 58]").
It now uses the names from your own document ("[swept extrude ma0]", the lip's corner arc you drew as `ma0`). You can
type that name into a support or a load and it lands on exactly that face.

**Keyed shafts can be studied.** A shaft with a keyway used to be refused outright, because the keyway's side wall meets
the round surface at 80 degrees and the mesher only took edges of 90 degrees or more. We measured what the mesher can
really do on small test blocks: edges down to 60 degrees mesh cleanly, with every element inside the same quality band
as before. So the limit is now 60. A 4 mm keyway in a 24 mm shaft meshes in about 10 seconds and its stress in tension
matches the textbook value to four figures.

**What is still refused, and the screen says so with both numbers.** An edge sharper than 60 degrees, or a flat face
corner sharper than 36 degrees, is refused with the part's angle and the angle the mesher takes. The end of a part-way
flat on a shaft (a 33.6 degree corner) is still refused; that one is measured and listed as the next thing to fix.

**Still to do in this arc** (designs measured and passed): the enclosure's thin lip settling every time, a quality fix
on one coarse plate mesh, and spheres (a ball-ended pin, a thick sphere under pressure).
