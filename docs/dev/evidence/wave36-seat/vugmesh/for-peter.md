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

**Long thin walls with a lip can be studied.** A 320 mm wall with a 1 mm lip on top used to be refused almost at once,
with a message that miscounted what had happened. It now meshes, and pulled by a known force its stress matches the hand
calculation to better than eight figures. If the mesher has to stop adjusting an edge to finish, the screen says so and how many times;
if that ever costs quality, it refuses the part and says that. Picture: frames/06-lip-wall-studied.png.

**Long parts are quicker.** The mesher was also filling the empty space around a long part. It no longer does: the 320 mm
wall's mesh went from about five and a half minutes to under one, and comes out exactly the same.

**Balls and domes can be studied.** A pin with a ball end, a ball on a rod, a dome, a round-bottomed drilled hole: all
refused before, all take a few seconds now. We checked the stress in a thick hollow ball under pressure against its textbook
formula: within 2.1 % on a coarse mesh and 0.14 % on a fine one, and the screen's own estimate of its error was larger
than the true error each time. Pictures: frames/07-ball-ended-pin-studied.png and frames/08-round-bottomed-hole-studied.png.

**A few coarse meshes have better-shaped pieces.** A plate with a hole at the coarsest setting had one badly squashed
element next to the hole. The mesher now moves it out of the way when there is room. Answers did not change by more than
0.06 %, so there is no picture: nothing on the screen looks different.

**What is still refused, and what the screen says.**

- A whole ball inside a part (a ball-shaped hollow, say): "... sphere patches that reach at most one of their two poles;
  cut a whole ball in two with a plane and study one half". Picture: frames/09-whole-ball-refused.png.
- A ball cut off at a sharp rim, 60 degrees or less. At exactly 60 it tries for about 15 seconds before it gives up.
- As before: an edge under 60 degrees, and a flat face corner under 36 degrees (the end of a part-way flat on a shaft).

**One number we showed you before was wrong.** The thin-walled enclosure was reported at a peak of 50 MPa and a factor of
safety of 5.5. That peak was an accident of that one mesh, and the screen did warn that it was not settled (77 %).
An earlier fix to the mesher gives a better mesh, settled to 5 %: the enclosure's peak is 20.6 MPa and its factor of
safety 13.4. It did not yield then and it does not now. The picture is re-made: vugthin/frames/02-enclosure-studied.png.

**What we would do next.** A few hollow curved parts still end up with one squashed element that has no room to move. They
are listed with their figures.
