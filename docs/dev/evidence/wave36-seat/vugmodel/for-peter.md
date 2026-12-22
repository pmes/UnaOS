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

**Builds, with one thing left out**
- **Bracket** with a gusset, rounded corners and four holes. Draw the gusset a few millimetres into the bracket. If its edge only
  touches the inside round, it is refused. `frames/02-bracket.png`
- **V-groove pulley** with hub, keyway and set screw. Not yet: a chamfered bore with the keyway through it. `frames/03-pulley.png`
- **Hex bolt blank** with a chamfered tip and a rounded neck. Not yet: the 30 degree crown on the head. It is the same missing cut as the
  pulley's, a flat across a cone. It is designed and is next. No threads. `frames/04-bolt-blank.png`
- **Grip knob** with a lobed outline, rounded over the top, and an insert hole. Not yet: finger grooves cut through a rim that is
  already rounded. `frames/05-knob.png`
- **Snap-fit clips** on a lid, one drawn and one mirrored. Not yet: rounding the foot of a clip narrower than its lid, which is where a
  clip breaks. `frames/10-snap-clip.png`

The tapered handle builds, but a lanyard hole drilled across a round taper does not.

**Two smaller things**
- Holes in a grid: one pattern takes rows as well as columns. Changing the number of rows leaves the others' names alone.
- You can round an edge after drilling the holes and still call the edge by its plain name.

**What this needs next.** Parts with a sloped cut across a round face, the housing and the cover here, cannot go through the strength
study until the mesher learns that edge. Taper, sweep and grids are typed; they have no key on the screen yet.

**How it is checked.** The volume of each new shape matches the formula you would use by hand, to 12 digits.
