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

**What it does not do yet**
- The bodies are glued. They cannot slide, open a gap or be pressed together with a tight fit, and the glue's own strength
  is not checked. A loose pin in a hole will read too stiff.
- The two faces must have the same outline. A small foot on a large plate is refused, and the screen says so.
- Vibration and buckling still take one body.
- The metal figures (strength, stiffness, expansion) are from memory of published tables and marked "recalled" on the
  screen until someone checks them.
