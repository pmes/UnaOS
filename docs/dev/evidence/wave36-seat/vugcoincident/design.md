ALIGN: (VUGCOINCIDENT, ledger SR1337, plan arc VUG-BREP-COINCIDENT owed by SR1332; modelling lane; cut d48264d38)
(a) CODEX §2 handler: Vug (3D, "CAD viewing, editing, and CAM/Slicing", docs/CODEX.md:45). What this arc is FOR: the
    boolean that every hole, pocket, boss and joined wall is made by must accept operands whose faces lie ON each other
    (a cutter exactly as long as the plate is thick, a boss standing on a face, two boxes sharing a wall). Seam:
    shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104: ONE no_std + alloc core, unaos/libs/cad/brep_core (forbid(unsafe_code),
    geom_core / sketch_core / mesh_core by path, already the boolean's only home). The capability is an extension of
    its ONE classifier road (src/bool.rs `boolean`, src/classify.rs `class_of`); no second boolean, no new crate, no
    new dependency, Cargo.toml / Cargo.lock untouched, geom_core / sketch_core untouched (see "2D region" below).
    Callers: host face vessels/vug-view and the UnaOS face unaos/crates/user-vug, both through vugface_core (F1 / F2)
    and doc_core's replay (SR1332 `Stmt::Combined` / `Stmt::Boolean` -> brep_core::union / difference / intersection).
    The fns each face will call are the three unchanged signatures `brep_core::union(&Brep, &Brep, Tol)`,
    `difference(..)`, `intersection(..) -> Result<Brep, Refusal>` (through doc_core replay), and both faces show the
    same thing: the result body (tessellated by `brep_core::tessellate`), or the refusal by name at the feature line.
    Nothing lands outside the core: no face file, no kernel file, no unaos/crates file, no doc_core file.
(c) Rows kept, each checked against the diff:
    - BP-shape-2: the capability stays in brep_core, linked by both faces (no host-only or kernel-only code).
    - BP-handlers-4: no face logic added; vug-view / user-vug untouched.
    - BP-vug-1: every new coordinate, parameter and distance is f64; no f32 anywhere in the diff.
    - BP-vug-2: every new comparison (vertex snap, vertex-on-edge, edge-in-face, edge / edge crossing, co-surface
      test, seam alignment) takes the caller's `Tol` (lin, or lin / r for an angle on a circle, ang for directions);
      no epsilon literal is introduced.
    - BP-vug-4: pure: value in, validated Brep or named Refusal out; no I/O, clock, global state; alloc only;
      `cargo check -p brep_core --no-default-features` stays rc 0 (go-red logged).
    - BP-vug-6 (intent only in the document): untouched, no doc change.
    - vug.md §5 VUG-BREP-2 row: one exact-substring edit, `VUG-BREP-COPLANAR (merge coincident faces instead of
      refusing)` -> `VUG-BREP-COPLANAR BUILT by SR1337 (...)` and the row's contact list brought to what refuses
      after this arc. No BP invariant is new or changed (§2 untouched).
(d) LAWS: §3 (one arc, blueprint front gate, ledger row, never stash / push / rewrite), §4 (executor builds and proves
    its own fixture; host cargo only per the brief), §5 (verification from execution: closed-form tests, go-red by
    mutation, a pipe never launders a verdict, counts with their sha), R131 (this design before any edit).

MEASURED AT d48264d38 (brep_core read whole; line numbers at the cut)
- The refusal: src/bool.rs:394 `Intersection::Coincident => return Err(contact("coincident faces", 0, ida, idb))`.
  Every other contact the arc must settle is refused earlier or later in the same fn:
  :417-427 step 2 `Contact "vertex on face"` (any vertex of one operand on a face of the other, Inside OR Boundary);
  :277-283 `edge_meets` `Meet::On` -> `"edge on face"`; :301 a pierce on the other face's boundary -> `"edge meets
  edge"`; :496-498 a section span on a face boundary -> `"section along an edge"`; :499-501 `"tangent faces"`.
- The classifier ALREADY has the ON classes: src/classify.rs:33-40 `Class::{In, Out, OnSame, OnOpposite}`,
  `class_of` :481-493 (`Body::locate` :402 returns `On(face)` within Tol, then the outward-normal dot), and the
  selection at src/bool.rs:581-587 already reads OnSame / OnOpposite with the Requicha-Voelcker / Mäntylä table.
  What is missing is upstream of it: nothing ever produces a fragment that IS on the other solid's boundary, because
  every such contact refuses first. The arc therefore extends the road at steps 1-5 and 7; step 6 (the table) is
  kept and factored into one documented fn.
- The planar split is a 2D dart arrangement of line and arc pieces (src/bool.rs:715-826 `split_planar`, classify.rs
  `where2` / `inner_point` / `area2` / `start_angle`): this IS the planar region machinery. sketch_core has no
  region boolean (profile.rs only nests non-crossing loops: "Loops are assumed not to cross"), geom_core has none
  (polygon.rs: area / centroid / orientation). The overlap region of two coplanar faces is obtained by imprinting
  each face's boundary pieces onto the other and classifying the fragments of the existing arrangement: the 2D
  boolean is done in place, by the existing arrangement, in the face's own (u, v) = its plane frame. No new shared
  capability is needed; geom_core and sketch_core are NOT touched.
- Cylinder faces are uv-rectangles split only by full-span iso lines (src/bool.rs:830-924 `split_cylinder`); its
  `side()` (:884-897) finds exactly ONE piece per rectangle side.
- `surface::intersect` (src/surface.rs:156-211, SR1325) returns `Coincident` for: plane / plane (same plane, either
  normal), cylinder / cylinder (parallel axes, same radius, coaxial: `CircleCircle::Coincident`), and via
  `coaxial` / `sphere_sphere` for co-surface cone, sphere, torus pairs.
- validate (src/validate.rs) refuses a non-manifold EDGE (`CoEdgeCount { edge, uses }`, :410-411) but has no vertex
  check; the empty result is `Ok(Brep::new())` (src/bool.rs:592-594, "an empty result is an empty Brep", the row's
  words), which SR1332's replay maps to `EmptyBody`. That name is kept: a zero-volume result returns the empty Brep.
- Suites at d48264d38 (this seat, CARGO_TARGET_DIR tgt-vugC, `cargo test --offline --locked --no-fail-fast` on the
  ten cad crates + vug-view): EXIT 0, 69 test binaries, 553 passed / 0 failed / 0 ignored (log baseline.log; the plan's 381 + 144 was at 99a98dab6, SR1325 + SR1331 added 28). brep_core alone: 73 passed (3 unit + bool 7, curves 5, fillet 19, names 12, primitives 9, ssi 6, sweep 7, validate 5).

THE MECHANISM (src/bool.rs `boolean`, the one road; each step names what it replaces)
0. Working vertices: operand 0's vertices, then operand 1's; a vertex of operand 1 within Tol.lin of a vertex of
   operand 0 IS that vertex (snap; one working index; the Contact a / b of a later refusal names both operand Ids).
1. Face pairs (unchanged table call). `Coincident` is no longer a refusal:
   - plane / plane (same plane, either normal): a CO-SURFACE pair, recorded;
   - cylinder / cylinder, both uv-rectangles: a co-surface pair when their axial overlap is <= Tol.lin (they touch
     along a circle) or when their u-ranges are the same set in a common frame (full / full with seams on one
     generator to Tol.lin / r, or equal partial ranges); otherwise `Contact { what: "partial overlap of coincident
     cylinder faces" }`;
   - every other co-surface pair (cone, sphere, torus, a cylinder face without a uv box):
     `Contact { what: "coincident cone, sphere or torus faces" }`.
   Curves pairs as today.
2. Contacts ON edges (replaces step 2's "vertex on face" refusal): every vertex of one operand lying on the interior
   of an edge of the other (curve distance <= Tol.lin, parameter inside by more than Tol) splits that edge at the
   vertex's working index; every crossing of an edge of one operand with an edge of the other at interior points of
   both (line / line by closest approach <= Tol.lin, line / circle and circle / circle through geom_core
   `line_plane`, `line_circle2`, `circle_circle2`, `circle_plane`) is ONE new working vertex splitting both; a
   tangent crossing refuses `Contact { what: "tangent edges" }`. Ellipse / NURBS edges are skipped here exactly as
   `curve_dist` skips them today (their faces still refuse at step 3 if they meet anything).
3. Pierce (as today), with `Meet::On` no longer a refusal (an edge lying in a face is an imprint, step 4b) and a
   crossing already split at step 2 skipped; a boundary crossing NOT split at step 2 keeps `"edge meets edge"` as the
   safety refusal.
4. Sections: the end points on each curve are every working vertex on it (curve distance <= Tol.lin) lying in both
   faces (not Outside), not only pierce points (for every pre-existing passing case the two sets are equal: any
   other vertex on a face was refused at step 2). Each span by its midpoint:
   - Inside / Inside: a new section edge (today's road, with the "tangent faces" check);
   - Boundary of one face / Inside the other: the span IS a piece of an existing edge of the first face's operand
     (found by its two end vertices and its midpoint within Tol.lin; none found keeps `"section along an edge"`):
     it is an IMPRINT on the second face (after the same tangent check);
   - Boundary / Boundary: two coincident edge pieces, merged at step 5; nothing new.
   4b. For each co-surface pair: every boundary piece of one face whose midpoint is Inside the other is an imprint
   on the other (this catches an edge both of whose faces are co-surface with the other operand's faces, which no
   transversal pair produces). Imprints are deduplicated per face.
5. Edges split at all their split points (step 2 + pierce). A piece of operand 1 with the same two working end
   vertices as a piece of operand 0 and its midpoint within Tol.lin of it IS that piece (one working edge; the
   co-edges of operand 1 take it with `reversed` xor the sense difference, read from the tangents at the midpoint).
   Faces split by sections AND imprints: a planar face by the existing dart arrangement (`split_planar`, the edge list
   deduplicated), a cylinder face by `split_cylinder`, whose `side()` becomes `side_chain()`: every piece lying along
   the rectangle side (midpoint on the side's iso line inside its range), ordered along it, the sum of their spans
   equal to the side's length within Tol.lin per piece, else `"pierced curved face boundary off the cut grid"` as
   today; for every pre-existing case the chain is the one piece `side()` found. A partial imprint on a cylinder
   keeps `Unsupported("partial cut across a curved face")`.
6. Classify (unchanged `class_of`) and select by THE table, factored into `pub fn select(op, operand, class) ->
   Option<bool>` (Some(flip) = keep) with the table in its doc comment:

       fragment of            union            intersection      difference A - B
       A, IN                  drop             keep              drop
       A, OUT                 keep             drop              keep
       A, ON-same             keep             keep              drop
       A, ON-opposite         drop             drop              keep
       B, IN                  drop             keep              keep, flipped
       B, OUT                 keep             drop              drop
       B, ON-same             drop             drop              drop
       B, ON-opposite         drop             drop              drop

   (Requicha & Voelcker, "Boolean operations in solid modeling: boundary evaluation and merging algorithms", Proc.
   IEEE 73(1), 1985, the regularised set operations; Mäntylä, An Introduction to Solid Modeling, 1988, ch. 15
   "Boolean operations", the ON-same / ON-opposite classification: union keeps one copy of a same-side overlap and
   drops an opposite one, A - B keeps A's opposite overlap and drops the same-side one, intersection keeps the same-
   side overlap.) The same-side copy kept is always operand 0's (rows A ON-same / B ON-same).
   6b. Re-merge: an imprint edge whose every kept use is by fragments of ONE source face (two sides of the same face,
   or both sides of a slit) is erased and that face re-split without it, so a face is split only where the kept and
   dropped parts meet (the merged same-side skin: operand 0's face stays one face; a flush cut through two coaxial
   cylinders leaves one side face). Section edges and original boundary pieces are never erased, so no pre-existing
   result changes.
7. Sew: an edge used more than twice refuses `CoEdgeCount { edge, uses }` (validate's own name: two solids joined
   along an edge only), any other count != once each way `NotClosed` (unchanged); shells and solids as today; then a
   vertex used by two shells, or lying in the interior of a result face or edge it does not bound, refuses
   `Contact { what: "solids meet at a vertex", a, b }` (a, b the operand Ids of the vertex and face / vertex);
   `validate` on the result (unchanged), so every returned body passes `validate`.

NAMES (SR1331 unchanged): a kept fragment carries `Source::Operand { k, of }` of the operand the table kept it from
(the existing emit, src/bool.rs:635); a same-side overlap keeps operand 0's source (B ON-same is always dropped), and
after 6b operand 0's face is one face, so a reference minted on it before the boolean, lifted by
`Source::Operand { k: 0, .. }`, resolves on the result (tested). A face that remains split into kept pieces keeps
SR1331's `Ambiguous` (owed VUG-BREP-NAMES-SPLIT, unchanged). Imprint pieces keep their edge Names; sections stay
`Boolean / Section`.

CO-SURFACE PAIRS HANDLED (exactly): plane / plane (any coplanar pair, same or opposite normal, any overlap); coaxial
equal-radius cylinder / cylinder uv-rectangles touching along a circle (any seam angle) or overlapping with the same
u-range (full cylinders with aligned seams: every pair built by the same primitive / extrude and moved along its
axis, or rigidly with its partner). Refused by name: other co-surface cylinder overlaps ("partial overlap of
coincident cylinder faces"), every cone / sphere / torus co-surface pair ("coincident cone, sphere or torus faces"),
tangent contact kept tangent-named: a cylinder lying on a plane or two parallel cylinders tangent refuse at the
existing `"edge tangent to face"` / `"tangent faces"` (both say tangent; tested), an arc imprint tangent to a face edge
at `"tangent curves meet"`, a tangent edge crossing at `"tangent edges"`.

WHAT I WILL NOT DUPLICATE: no second boolean or classifier (the ON classes and `class_of` exist); no 2D polygon
boolean (the dart arrangement is the region machinery); no new intersection arithmetic (geom_core's line_plane,
line_circle2, circle_circle2, circle_plane, the existing curve_dist / curve_param); no new refusal type (Contact,
CoEdgeCount, Unsupported, the empty Brep); no change to validate, classify, names, mass, tess.

FILES AND SHAPE
- unaos/libs/cad/brep_core/src/bool.rs: steps 0-7 above (vertex snap table, edge / edge and vertex / edge splits,
  co-surface pairs, imprints, piece merge, `side_chain`, `select` with its table doc, re-merge 6b, the sew and
  manifold-vertex checks); module doc updated (road steps 1-7, the contact list).
- unaos/libs/cad/brep_core/src/lib.rs: `pub use boolean::select` beside `Op`; the `Contact` doc names the
  contacts that still refuse.
- unaos/libs/cad/brep_core/tests/coincident.rs (new): the tests below.
- unaos/libs/cad/brep_core/tests/bool.rs: `coplanar_union_refuses_by_name` CHANGES (it now succeeds) and is renamed
  `coplanar_union_keeps_one_skin`: before `assert!(matches!(got, Err(Refusal::Contact { what: "coincident faces",
  .. })))`, after `check(&r, 8 + 8 - 2, <pinned faces>)`. Every other line of the file unchanged.
- unaos/libs/cad/README.md (brep_core row: coincident faces), docs/dev/LEDGER.md (row SR1337 at the end),
  docs/dev/blueprint/vug.md (the one VUG-BREP-2 substring), docs/dev/evidence/wave36-seat/vugcoincident/ (design.md,
  suites before / after, names before / after, go-red logs, gates, ledger-check).
- NOT touched: doc_core, geom_core, sketch_core, mesh_core, step_core, volmesh / fea, any face, any kernel file,
  docs/dev/exec-branches.txt.

TESTS (tests/coincident.rs; every number a closed form named in the comment; tolerances measured on the first run,
printed, then pinned; SR1332 pinned 1e-14 relative on volume and that is the target)
- flush through hole: plate 40 x 30 x 10 (extrude of a rectangle) minus an r = 5 extrude of exactly 10 from z = 0:
  V = 12000 - 250 pi, A = 2(1200 - 25 pi) + 2(40 + 30)10 + 2 pi 5 10, validate, 7 faces, the top and bottom faces
  one inner loop each; the same cutter extruded from z = 10 along -z by 10 (same numbers); blind pocket from the top
  face down d = 4 (V = 12000 - 100 pi, 8 faces).
- boss: a 10 x 8 x 5 box on the top face (union: V = 12000 + 400, A = 3800 + 340 - 2 x 80, 11 faces, no face of the
  boss's bottom left); an r = 5, h = 6 cylinder on the top face (V = 12000 + 150 pi, A = 3800 + 60 pi, 8 faces).
- two unit-section boxes sharing a full wall (union V = 2, A = 10, 10 faces: coplanar outer faces LEFT AS TWO,
  pinned; why: a face merged across operands would carry two operands' sources, which SR1331's one-source-per-face
  model cannot name, and the coplanar pair is a valid body validate accepts; a cross-operand face merge is owed
  VUG-BREP-MERGE-COPLANAR), a partial wall (2-cubes offset by half a side: V = 16, A = 44, 12 faces), an L (V = 3,
  A = 14, 11 faces).
- box minus an identical box = the empty Brep (the crate's empty result, SR1332's EmptyBody); box intersect a box
  sharing only a wall = the empty Brep; box union an identical box = the box (6 faces).
- two boxes touching along an edge: union refuses `CoEdgeCount { uses: 4 }`; difference is A unchanged; two boxes
  touching at a corner: union refuses `Contact "solids meet at a vertex"`.
- corner notch: a 2-cube minus a 1-cube flush on three faces: V = 7, A = 24, 9 faces.
- coaxial r = 2 cylinders: stacked (heights 3 and 4) union = one cylinder V = 28 pi, A = 2 pi 2 7 + 2 pi 4, the
  shared cap gone, the two side faces left as two (4 faces, pinned); the same with the upper one turned 1 rad about
  the axis (seams apart: same numbers); overlapping (z 0..10 and 5..15): difference = the shorter cylinder V = 20 pi
  (3 faces), union V = 60 pi (4 faces after 6b), intersection V = 20 pi.
- for every pair above: A u B == B u A (volume, area, face count); V(A) == V((A - B) u (A n B)) computed by the
  union of the two results (itself a coincident boolean); the pair moved by one arbitrary rigid transform
  (rotation about a skew axis + translation) gives equal volume, area, face count; operand B offset by Tol.lin / 2
  is still ON (same face count, volume within Tol.lin x area); offset by 10 Tol.lin is the old road: the through
  cutter raised 1e-5 leaves a real 1e-5 skin at the bottom (V = 12000 - 25 pi (10 - 1e-5), 8 faces), the boss
  raised 1e-5 is a disjoint union (2 solids): both correct, the gap is ten tolerances wide and real.
- names: the boss union's annulus carries Operand { k: 0, of: <plate top src> }, the boss sides Operand { k: 1 }; the
  flush hole's bore Operand { k: 1, of: <cutter side src> }; the overlapping boxes sharing their bottom plane: a
  reference minted on operand 0's bottom before the union resolves (lifted by Operand { k: 0 }) to one face after.
- the decision table: `select` pinned on all 24 entries, and one behavioural case per ON row (same-side and
  opposite overlaps under each of the three ops with their closed-form volumes).
- what stays refused: coaxial full cylinders with seams 1 rad apart overlapping -> "partial overlap of coincident
  cylinder faces"; two identical spheres -> "coincident cone, sphere or torus faces"; a cylinder lying on a plate ->
  a tangent-named Contact; two parallel tangent cylinders -> a tangent-named Contact.
- Every pre-existing brep_core test unchanged except the one named above; the other cad crates and vug-view
  unchanged (name sets before / after compared). Go-red: one mutation per decision-table row (8), plus the
  co-surface gate, the piece merge, the vertex snap, side_chain, re-merge 6b, the manifold-vertex check and the
  no_std check, each logged and the file restored byte-identical by sha256.

CALLERS: refusal names that change (for the seat's fold)
- brep_core union / difference / intersection: `Contact "coincident faces"` no longer exists; for plane / plane and the
  supported cylinder pairs the call now returns a body (or the empty Brep, or `CoEdgeCount`, or `Contact "solids meet
  at a vertex"`); cone / sphere / torus co-surface pairs refuse `Contact "coincident cone, sphere or torus faces"`;
  unsupported co-cylinder overlaps `Contact "partial overlap of coincident cylinder faces"`. `"vertex on face"` and
  `"edge on face"` no longer exist (settled, or caught as a non-manifold vertex). New names: `"tangent edges"`,
  `"solids meet at a vertex"`, `"partial overlap of coincident cylinder faces"`, `"coincident cone, sphere or torus
  faces"`.
- doc_core at the fold (SR1332, exec-rmbp-vugdocbool 46b6b7a4a, read only): tests/bool.rs
  `every_body_refusal_names_its_line` asserts the flush cutter (`plate_with(0.0, 10.0, " as=cut into=plate")`) fails
  with `Fault::Flush { refusal: Contact "coincident faces", hint: FLUSH_HINT }` (lines 258-267): under this arc that
  replay SUCCEEDS (V = 12000 - 250 pi), so that block changes and `Fault::Flush` / `FLUSH_HINT` lose their only
  producer (the seat retires them at the fold). No other doc_core test at 46b6b7a4a builds a coincident pair (its
  fixtures extend every cutter past the faces: -1 / 12, 5 / 15); their numbers are unchanged.

OWED (proposed): VUG-BREP-MERGE-COPLANAR (merge coplanar adjacent faces across operands, needs a two-source face
name), VUG-BREP-COSURFACE-CURVED (cone / sphere / torus co-surface pairs and offset-seam cylinder overlaps, after
M3 trimmed faces), VUG-BREP-NAMES-SPLIT (unchanged).

---------------------------------------------------------------------------------------------------------------------
THE SEAT'S VERDICT (verbatim first line): MEASURE: PASS — the existing classifier's ON classes are finally fed (the
refusals upstream were the defect), one road, the regularised table checked row by row against Requicha-Voelcker and
correct, no 2D boolean added, every returned body validated. Conditions 1-7 (near-coincident band sweep; chains;
five rigid motions; overhang / open slot / side-coplanar cutter / twin pockets; `select` the only table, regularised
on an all-four-classes fixture; the changed test quoted; the default seam of a circle extrude measured).

AS BUILT (three departures, reported to the seat before the commit):
1. Contact "sliver thinner than the tolerance" (bool.rs `classify`): a fragment sample ON a face of the other solid
   whose normal is not parallel to the fragment's (not co-surface) is a sliver thinner than 2 Tol; refused by name.
   Found by condition 1: offsets in (Tol, 2 Tol] refuse it (the cutter) or the existing "sub-face sample on a
   boundary" (the boss's sunk foot strip); |s| <= 1 is ON, |s| >= 5 the old road.
2. 6b: a re-merged piece takes the decision of the pieces it is made of (their samples inside it, `sub_holds`), not a
   fresh sample (which lies on the erased imprint, on the other solid's boundary by construction).
3. tess.rs untouched: stacked coaxial cylinders with seams 1 rad apart give a valid body with the closed-form mass that
   `tessellate` refuses by name (`Triangulation`: tess snaps a cylinder side to its uniform u grid). Owed
   VUG-BREP-TESS-CHAIN.
Condition 7 (measured): sketch_core's profile of a lone circle starts at angle 0, so the extrude's seam is the generator
through centre + r x the sketch frame's x axis. Two coaxial circles drawn in sketches that share the x axis (the same
sketch frame moved along its normal, the default way a second sketch is placed on a parallel face) are seamed on one
generator and supported; a sketch frame turned about the axis turns the seam, and an overlapping pair then refuses
"partial overlap of coincident cylinder faces" (stacked, touching only along a circle, is supported at any seam angle).
A user meets the refusal only by overlapping two equal coaxial cylinders drawn in differently-oriented sketch frames.

2/2 (the seat's grant after item 3: "brep_core/src/tess.rs, as a SECOND commit (same ledger id, 2/2)"): tess.rs
`strip`. A cylinder face whose boundary carries a node the uniform u grid does not meet (or does not use) is the strip
between its bottom and top node chains, zipped by u, with a fan from the second node of a chain over each straight
side's nodes; each triangle counter-clockwise in (u, v), flipped with the face, every boundary node used (watertight),
the chord witness unchanged (a miss halves the step). Where the grid meets every boundary node the grid is kept, so
every face that tessellated before tessellates byte-for-byte as before (cones, spheres, tori keep the grid road and its
Triangulation refusal). What a face shows for the offset-seam stacked cylinder: commit 1 alone, the refusal
`Triangulation` at that body; with 2/2, the cylinder drawn, closed, at the face's chord.
