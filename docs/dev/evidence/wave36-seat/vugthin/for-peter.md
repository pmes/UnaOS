# Thin walls can now be tested (vugthin, SR1539-SR1543)

## What was wrong

The box enclosure with 2 mm walls could not be stress-tested: the program worked for minutes and then gave up. The 2 mm walls
were not the problem. A flat 2 mm or even 1 mm plate tested fine. The trouble was the 1 mm lip around the top of the box.
Each time the program tried to fit its small pieces into the lip, it fixed one spot and missed the next one, over and over.

## What now works

- The program reads how thick each wall is the first time it tries, and sizes the whole wall at once. The enclosure now goes
  through in about 25 to 50 seconds instead of failing. A 1 mm rib on a plate goes through in 2 tries instead of 11.
- Before a test starts, the screen says what it will cost: "about 63649 to 254596 elements, about 498 to 1990 MB, minutes;
  the thinnest wall 0.993 mm between ... and ...". It is a range on purpose: the real count has always landed inside it.
  Picture: frames/01-enclosure-forecast.png.
- (Corrected later: the figure is 13.4, not 5.5; the old peak was an accident of that mesh, as its 77 % warned. See vugmesh/for-peter.md.)
- The enclosure tested end to end: it does not yield (factor of safety 5.5 against aluminium 6061-T6's yield). The screen also
  says its peak stress is not a firm number: the stress around the peak varies by up to 77 % between neighbouring pieces. That
  sentence is the honest answer. On a second, equally valid mesh the peak moved from 50 to 27 MPa.
  Picture: frames/02-enclosure-studied.png.
- If a thin wall would need more pieces than the machine allows, it is refused at once, naming the two faces, how thin the
  wall is, where, and how many pieces it would take. Picture: frames/04-filleted-enclosure-refused.png.
- Thin walls give right answers. A 2 mm strip bent like a plate comes out within half a percent of the textbook value. A
  thin tube twisted comes out within 0.002 % of the exact value.

## Still not built

- The enclosure with its inside floor rounded still fails to mesh at the coarse setting. The screen now says first that it
  would take "tens of minutes or more", and it gives up after about 5 minutes. At a finer setting it meshes, but it needs
  about 270,000 pieces, more than this machine can solve.
- The shell command (hollow out a box with 2 mm walls in one step). Its design is written down; it is the next job.
- One meshing shortcut that would make thin walls about twice as fast was measured and turned down: it lowered the mesh
  quality on a plain plate with a hole.
