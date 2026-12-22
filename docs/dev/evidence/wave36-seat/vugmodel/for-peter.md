# Ten ordinary parts

I drew ten parts a person would make in their first month, the way they would draw them. Most were refused somewhere. This page says
which ones now build, with a picture of each. The full list of what was refused, and why, is `gaps.md`.

**Builds now**
- **Flanged bearing housing** with a stepped bore, a circlip groove, four bolts and four ribs sloping up to the boss. A sloped cut
  across a round face used to be refused everywhere; it is now exact. It can be modelled and exported but not yet studied.
  `frames/01-bearing-housing.png`
- **Gearbox cover** with its pocket, gasket groove, bolt holes, bored boss and two sloped ribs. It can be modelled and exported but not
  yet studied. `frames/07-gearbox-cover.png`
- **Hinge leaf** with three countersunk M3 screws and rounded corners. The program refused the screws and blamed the wrong thing.
  It now also takes a countersink deeper than the sheet it is in. `frames/08-hinge-leaf.png`
- **Tapered handle.** An extrude can lean its walls: add `taper=1.5` for 1.5 degrees. A minus sign leans them outward. The same word
  gives a moulded part its draft, inside and out. If the taper would close the shape before its end, the program says how far along
  that happens and the largest taper that fits. `frames/09-tapered-handle.png`
- **Pipe elbow** with straight legs and bolted flanges. New: `sweep` carries an outline along a path of straight runs and arcs. It can
  also cut, for a groove. If a bend is too tight for the outline, the program says by how much. `frames/06-pipe-elbow.png`

**How it is checked.** The volume of each new shape matches the formula you would use by hand, to 12 digits.
