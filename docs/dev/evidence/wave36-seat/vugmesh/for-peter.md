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

**A shaft with a hole drilled across it can be studied, and so can a keyway with round ends.** Until now you could draw them and
send them out, and the study said no. Both take a few seconds. For a 20 mm shaft with a 4 mm hole, pulled, the stress beside the
hole comes out 3.55 times the plain shaft's, and a finer mesh gives the same to a seventh of a percent. DERIVED, and checked: for a very
small hole the stress halfway through the shaft must be 3 times the plain shaft's. We ran smaller and smaller holes and it goes there:
3.25, 3.04, 3.00. STILL FROM MEMORY: the printed chart (Peterson's) for this hole. Nobody here has the book open, so the 3.55 itself has not
been set beside it. Just under the surface the stress is a little higher than halfway through, and that is the figure the screen gives. Pictures: frames/10-cross-drilled-shaft-studied.png and
frames/11-round-ended-keyway-studied.png.

**A hole much wider than 0.4 of the shaft is the limit.** At 0.45 to 0.5 it works at some sizes and not at others. When it does not, the
screen says the hole is too wide and what you can do. Past half the shaft it was refused at once; since SR1715 it is studied to
0.76 of the shaft (frames/12-wide-cross-hole-studied.png) and refused past that (frames/18-cross-hole-too-wide-refused.png).

**The cost said before a study is now right.** It used to be far off on parts with small features: one keyed shaft was said to need
193,000 to 772,000 elements and took 90,000; an enclosure was said to take "tens of minutes or more" and takes two. On every part
we have, 70 of them, the count now falls inside the range the screen gives.

**Badly squashed elements are put right, and any that are left are said.** Some round parts had elements folded almost flat by the wall
they lie on. They could give a false peak: a thin rod with a ball end showed 60 MPa halfway down the rod, where nothing happens. It now
shows 42 MPa at the neck, where the stress really is. The stepped shaft you have seen moves from 76.9 to 71.1 MPa on its coarse mesh and
now agrees with the finer one; its coarse mesh is also made about ten times quicker. If a folded element is left, the screen says how many and
where, and gives no figure for a peak that sits on one.

**No folded piece is left on any part we have.** A round boss at the coarsest setting kept one on its seam. Pushed sideways, it showed
124 MPa halfway up, where nothing happens. The mesher now puts a point there, and the highest stress is beside the foot of the
boss, 48 MPa, where a hand calculation says 51.

**A bolt, a pulley with a chamfered bore, and a housing with sloped ribs can be studied.** You could draw them and send them out; the
study said no wherever a flat cuts across a cone or a slope meets a round boss. All three take under a minute now. To check them we
squeezed each part equally on every face: whatever its shape, the stress must then be that same pressure everywhere, and it is, to a
millionth. The bolt's highest stress is in the small round at its neck, 33 MPa when pulled with 1 kN. The screen also names one badly
shaped piece in that neck, close to the peak; a mesh twice as fine gives the same peak to one percent. Pictures:
frames/13-bolt-blank-studied.png, 14-ribbed-housing-studied.png and 15-countersink-over-an-edge-studied.png.

**A 90 degree countersink that runs over the edge of a plate was refused; since SR1715 it is studied.** It leaves a knife edge of 45
degrees there; the mesher takes 40 now, so a countersink of 80 degrees or wider. frames/16-countersink-knife-edge-studied.png. An elbow
of pipe with drilled flanges works at some sizes and not at others; the four bolt holes in a narrow flange are what is hard, not
the mitres.

**A hole with a drill's point at the bottom can be studied.** Until now you had to leave the point off. Checked the same way, by an
equal squeeze on every face. Picture: frames/17-drilled-hole-with-its-point-studied.png.

**What we would do next.** The floor-filleted enclosure still has four flat elements (8.4 degrees; we want 9; it was 6.3). Holes between
0.4 and half of the shaft settle at some sizes only. The bolt's neck keeps one badly shaped piece. Edges sharper than 60 degrees, the 90
degree countersink over an edge among them, are not taken. Each is on the list with its figures.
