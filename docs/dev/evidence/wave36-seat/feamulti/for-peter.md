# Testing a design made of two materials

Until now a test took one body of one material. Now it takes several bodies glued where they touch: a steel insert in an
aluminium plate, a strip of two metals, a sleeve on a shaft. Give each body its material, open the study, press `g` to glue
the next body in, and run it.

What you get is one answer per body, each against its own metal's strength. The first line names the body closest to
failing, and there is never one safety figure for the whole thing.

Pictures, in `frames/`: 01 the insert glued in, 02 its result (yellow marks where no figure is given), 03 a heated
two-metal strip, bent, 04 two bodies that overlap, refused with how much they overlap.

**Where no number is given.** Where two different metals meet at a surface, the calculated stress keeps growing as the mesh
gets finer. On the heated strip it read 198, 222, 239 and 253 MPa on four finer and finer meshes, and it would not stop. So
that thin zone is left out of each body's figure, and the screen says how wide it is and how much of the body it covers.
Just outside it the reading does settle: 122, 127, 124, 127 MPa.

**A sharp inside corner is now always named, wherever the highest stress is.** Before, a shaft with a square-cut keyway
could be told "the part does not yield" because its highest stress was at the shoulder, and nothing was said of the
keyway's sharp corners, where a crack would start. Now the same shaft reads: factor of safety 3.242 *away from the sharp
inside corners at* the keyway's floor and its two ends, and then: no figure is given there, round the corner and study
again. The number and those words are one sentence, on every screen.

It matters. On an L-shaped bracket the stress at a sharp corner read 45, 57 and 83 MPa on three finer meshes, while a
little way off it held at 34. The same bracket with the corner rounded at 3 mm really reads 55. So the 34 is not the
rounded part's figure, and the screen says that too.

The two enclosures shown before are the same case: they read "does not yield" with sharp corners at the lip and nothing said of
them. Their factors stand (13.42 and 12.37) and now name those corners.

It also gives an answer where there was none. A clamped bar's highest stress is always at its clamp, so it used to get no
safety figure at all; now the clamp is named and the rest is judged.

Where the places left out carry more than half the load, no figure is given and the screen says so. The thin steel layer of
the two-metal strip is such a case.

**How I know it is right.** Four cases have an answer worked out by hand:

| case | this | by hand |
|---|---|---|
| two bars end to end, pulled | 0.0333328 mm | 0.0333328 mm |
| two bars side by side, stretched | 28,000 N | 28,000 N |
| two-metal strip heated 100 degrees, how much it bends | within 0.42 % | Timoshenko, 1925 |
| a shaft squeezed by its sleeve | 32.517 MPa | 32.516 MPa |

## Parts that touch without being glued

Two touching parts can now be a tight fit, or slide and open. One line in the design says which:

- `contact c1 study=t1 of=[shaft sleeve] interference=0.02`: the shaft is 0.02 mm too big for the sleeve. They grip.
- `contact c2 study=t1 of=[lug pin] kind=slide clearance=0.05`: the pin is 0.05 mm loose. They slide, and part where nothing
  presses them.

You need not type that line. Point at either part and press `j`: it offers a press fit; press `j` again for sliding, again for
glued. Type how much too big in mm (with a minus: how loose) and press Enter. `u` takes it back. Pictures 08 and 09 show it.

Pictures: 05 a sleeve pressed on a shaft, 06 a lug pulled on a loose pin, 07 the same lug with nothing to stop it turning, which is
refused, and the screen says how it is loose.

The answer says how hard the parts press, where hardest, how much of the face has opened, and then each part against its own
strength as before. In the pin joint only a quarter of the hole is pressed, on the side of the pull. Glued, the whole hole would
have shared the load, which no loose pin does.

| case | this | by hand |
|---|---|---|
| a sleeve pressed on a shaft | 10.758 MPa | 10.758 MPa (Lame) |
| two blocks pressed together | 7 MPa everywhere | 7 MPa |
| a roller on a flat (Hertz), 6 pieces to half the touching width | 0.7 % low | 289.58 MPa |

A tight fit is taken to grip: nothing slides while it is pressed. The screen says so, and gives the textbook figure for a fit that
could slide beside its own.

One older fault came to light. On a glued or pressed round face, one bad spot in the mesh could show a stress nearly nine times too high.
The sleeve's shaft first read 676 MPa; it is 79. That was put right for parts studied together first.

**One part alone had it too, and it is now put right.** I checked 250 studies of one part. In five of them the highest stress
was one bad spot: a pin with a ball end read 692 MPa where it carries 115, and a round boss on a plate read 249 where it
carries 97. A safety figure taken from those would have been far too low.

| part | it said | truly |
|---|---|---|
| a pin with a ball end, pressed on its ball | 692 MPa | 115 |
| a pin with a ball end on a foot, its rough mesh | 598 | 146 |
| a round-bottomed hole, its rough mesh | 78 | 74 |
| a round boss on a plate, pushed sideways | 249 | 97 |
| a ball on a thin rod | 60 | 42 |

The new mesher being joined to this makes far fewer bad spots, but with it alone the boss would still say 249; both cures are
needed, and both stay.

The error could also hide: for one part it made the
rough mesh and the fine mesh look closer than they were (3.5 % apart, truly 9.3 %). The shafts, the keyed shaft and the
enclosures shown in earlier pictures had their highest stress right, and those figures stand.

**What it does not do yet**
- Friction. The screen says how hard a fit presses, not whether it will hold a twist or a push.
- The glue's own strength is not checked.
- A shaft longer than its sleeve has to be drawn as lengths glued end to end; the screen says so when it refuses.
- A face that opens takes several solves, so it is slower: about 14 seconds for the pin joint. For thin, flat meshes this is now three
  times quicker (26 seconds became 8), with the same answer to the last digit. The pin joint is not one of those yet.
- The two faces must have the same outline. A small foot on a large plate is refused, and the screen says so.
- Vibration and buckling still take one body.
- The metal figures (strength, stiffness, expansion) are from memory of published tables and marked "recalled" on the
  screen until someone checks them.
