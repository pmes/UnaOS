# Joining a branch that adds a refusal

`doc_core::What`, `doc_core::Fault` and `make_core::Refusal` are said in one file, `unaos/libs/cad/doc_core/src/words.rs`, by matches with no `_` arm. A branch that adds a variant
does not compile after the join. That is meant. To mend it:

1. In `words.rs`, add one line to the match the compiler names: `What::NewOne(x) => format!("what is wrong; what to change")`. No program name, no brace,
   no full stop at the end; count from 1; lengths in mm.
2. In `unaos/libs/cad/doc_core/tests/words.rs`, add the variant to the list and to the match under it, and raise the count by one.
3. Add the row to `sentences.md` here.

If the branch wrote its sentence in `Display` of `doc_core::Refusal` (src/lib.rs) or of `Failure` (src/replay_study.rs), move the sentence into `words.rs` and leave the short
name before it out; those two only add the line and the column. A new kind of statement needs a line in `Kind::words` (src/lex.rs) in the same way.

# Joining a branch that changes the mesher, or keeps mesh digests

SR1759 and SR1757 change brep_core src/tess.rs. SR1759 changes the mesh of a face of a ring (a rounding, a bend) that has a cut in it; SR1757 adds triangles only where the mesher gave up before. In
`../vugcut/run/sr1572-digests.txt` five parts moved, listed in `sr1759.md`; take this branch's lines for those five.

If both branches change the mesher, only the parts with a rounding or a bend can differ for SR1759's reason. They are, under `docs/dev/evidence`:

- cadjoin: handle-butt-last, l-post
- vugcone: 03-pulley-rounded, 04-bolt-blank-full
- vugcut: keyed-shaft-study, radial-slot-study, shaft-cross-keyway
- vugmodel: 04-bolt-blank, 05-knob, 06-pipe-elbow
- vugnext: encl-floor-chain, shaft-cf, shaft-study, shaft-study-q4, encl-chain-study
- vugparts: 02-v-pulley, 03-pipe-elbow, 06-screw-cap, 07-clevis-fork, 08-gear-blank, 10-hand-wheel, 13-cross-drilled-end, 14-bend-with-drain
- vugten: 09-round-handle, 10-snap-clip
- vugthin: shaft-study-q2
- vugthread: 04-hex-bolt
- vugtorus: holes-in-foot-round, keyway-into-shoulder, knob-as-first-drawn

Any other part whose mesh digest moves at the join moved for another reason: look for it. A volume mesh made from one of the five starts from new triangles, so its counts move too;
none was run here.

# For the mesh executor: two rounds of one width that cross (SR1816)

A pipe tee as wide in its branch as in its run is one body now (`../vugcross/parts/01-pipe-tee.vug`; a manifold block beside it). Its new edge is two half ellipses
(`Curve::Ellipse`, on a cylinder on both sides) that share both their ends. At those two points, and only there, the two faces beside the edge have one tangent plane: the angle between
them runs from its widest half way along each arc to 180 degrees at the ends. A corner there has the two arcs and any seam that runs through it. A blind bore that stops past the
gallery's middle also leaves one face whose edge comes to such a point twice.

What brep_core's own mesher (src/tess.rs) gives there, at 0.3 and 0.05 mm: closed, no triangle of no area and none turned over within a chord of the point (tests/equal_rounds.rs
`unfolded`). volmesh_core has not been tried on such a part here: the tee is the one to try first, then the manifold.

# For the mesh executor: a new curve kind (SR1813)

`Curve::Lean` (brep_core src/lean.rs) is the edge of a slanted hole across a rounding or a bend, between a cylinder and a torus. volmesh_core and fea_core name no brep curve kind and
compile as they are; doc_core's study says such a part can be modelled and exported and not yet studied. `Curve::point`, `tangent` and `section::Section` answer for it as for `Curve::Spoke`.
Outside its own stretch (`Lean::lo` to `Lean::hi`) it has no point: `point` is infinitely far away there. brep_core's mesher gives its nodes on the exact curve, divided as a Spoke's.

`tessellate` never hands on a mesh with an edge of more than two triangles now: it goes finer, by as much as 64 times, or refuses (src/tess.rs `THINNER`). No kept part was one.

# For whoever adds a refusal to pixel_core or probe_core (SR1812)

Their refusals are said to a person by photo_core src/words.rs (`image`, `png`) and scan_core src/words.rs (`frame`, `recording`), and mesh_core's `Topo` by scan_core's `topo`. Neither
pixel_core nor probe_core was edited: pixel_core is linked by the kernel. The matches have no `_` arm, so a new variant in `pixel_core::Error`, `PngError`, `FrameError`, `RecordingError`
or `Topo` does not compile in photo_core or scan_core until it has its sentence there: on purpose. Add the arm and a line in that crate's tests/words.txt.

# For the mesh executor: a ball face with a cut in it (SR1930)

`Surface::Sphere` faces may be cut now: `brep_core::trim::is_cut` says which. Their edges are `Curve::Circle` as before, and there lies the trap: a circle there may be neither a parallel nor a
meridian of the face's own frame (a neck's mouth, a cross hole's). volmesh_core src/surface.rs, the band road's match on `e.curve`, reads |cf.z . f.z| < 0.5 as a meridian and every other circle as a parallel, so it would
take such a face and mesh another shape. Read in the code, not run.

- **Refuse for now**, `UnsupportedSurface`: any sphere face for which `is_cut` is true.
- **Accept as today**: a sphere face for which it is false. Those are what they were: a uv box, parallels and meridians only.
- doc_core stops a study, and its forecast, before the mesher for the first kind (src/study.rs `cut_ball`), so no document reaches it. A direct call of volmesh_core is not guarded.
- **To take one later:** `Section::on_face(&curve, &Round::face(..))` gives the circle in the face's (u, v) as it does for a rounding's edges. The box is the bound of the loops, not the face. A cut face keeps clear of its poles.

What brep_core's own mesher gives: the face laid out as a cut rounding is, nodes on the exact circle, divided further where it runs close by a pole. Closed at 0.3 and 0.05 mm (tests/ball_cut.rs `meshes`).

## The same where the face holds a pole (SR1933)

- **What is handed over.** A Sphere face whose box ends at v = +-pi / 2 and which is cut (`trim::is_cut`). The pole is a vertex; two edges of the face, great circles, end there, as in a turned dome. No vertex loop and no edge of no
  length. A face split along the two is an ordinary one: only in (u, v) does the pole open into a whole side of the box, and `trim::unrolled` gives a level piece there that belongs to no edge (`Piece::pole`), so a row can be longer
  than its loop has edges.
- **A new edge kind on a ball.** A scallop's edge is `Curve::Torus`, a `TorusCut` with `major` 0: `TorusCut::surfaces` says a Sphere and a Cylinder. It closes on itself, or runs from a wall to a wall.
- volmesh_core was not touched and compiles. doc_core's `cut_ball` stops the study and the forecast of these as of the others.
- **What brep_core's own mesher gives.** The pole is cut off by a level ring of own nodes at half the way to the nearest other edge, a step at most, and a fan of triangles runs from it to the pole's vertex. The edges that run to the pole
  have a node at that height, so the faces beside them have it too. Each edge has two triangles, no triangle is without area, none is turned over (0.3 and 0.05 mm).

# For the mesh executor: two rounds that cross, neither through the other (SR1935)

- **What is handed over.** An edge `Curve::CylCyl(c)` as before, but `c.open()` is `Some((lo, hi))`: the curve is no whole turn. Here c.r + |c.offset()| >= c.big, c.f is the round that is walked (it may be the wider one) and c.big is the
  other. The edge's own t0..t1 lies within lo..hi; outside that `eval` has a root of nothing and gives no number. For every other CylCyl `open()` is `None`.
- **What must not be asked of it.** `c.bend()`, `c.speed()` and `c.piece()` are of the whole turn: use `bend_on(t0, t1)`, `speed_on(t0, t1)` and `pieces(t0, t1)`, which give the old figures where the curve is whole.
- **Where volmesh_core reads it as a whole turn** (read, not run): src/surface.rs `cross_radius` and the arms on `Curve::CylCyl` at 377 (`c.bend()`), 427, 516, 543, 592, 610 (`c.r` taken as the narrower round), 628, 774 and 817; src/profile.rs `Warp::Cross`;
  src/general_curved.rs 343.
- doc_core's `unread` (src/study.rs) stops the study and the forecast of a part with such an edge, one body or several. A direct call of volmesh_core is not guarded.
- brep_core's own mesher divides such an edge as it does a ring's section (src/tess.rs `ring_nodes`).
- **On a taper (SR1936)** the edge is `Curve::ConeCyl(c)` with `c.span` `Some((lo, hi))`: t is then the angle about the CONE's axis (c.g), not the cylinder's, and `eval` gives no number outside the span. ConeCyl is refused by the
  mesher as it is (UnsupportedCurve), and doc_core's `unread` stops this one before it with its own words. The field is new: ConeCyl is named nowhere in volmesh_core or fea_core, and both compile.

# For the mesh executor: feet, drafted rims, and a stop (SR1988, SR1989, SR1991)

- **No new kind of face or edge.** What a web's foot, a vane's foot and a drafted rim hand over is planes, cylinders, cones and rings, with lines, circles, ellipses and the crossings of two rounds already known.
- **Where they stand is new.** A `Curve::Ellipse` between two BLEND cylinders of one radius: the mitre at a sharp corner, upright walls or leaning; on a drafted block it runs over 180 degrees less the corner's own angle, not a quarter. A blend's face may be over a quarter of a turn, or under. A ring blend meets a CONE wall along a circle (a drafted plate's round corner). A foot's
  face ends on a boss in a `Curve::CylCyl` or, on a drafted one, a `Curve::ConeCyl`, and may have a rim on its floor shorter than its edge on the wall, or in two pieces.
- volmesh_core and fea_core were not touched and compile. No study of such a part was run here.
- **A stop.** `brep_core::tessellate_watched(b, chord, tol, watch)` gives `None` when the watch says no; `mesh_forecast` gives the work beforehand, in looks (src/meshwork.rs), not seconds. volmesh_core src/bonded.rs 469 calls `tessellate` at 0.05 mm with no watch, inside a study whose own stop is not heard there (SR2121).
- **A finer try.** A flat face whose outlines cross as drawn is drawn finer now, while it has no more than 1,500 points, where it was refused at once (SR1999). `Refusal::Triangulation` is still what is left.
