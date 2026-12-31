VUGMERGEEDGE — DESIGN (VUG-BREP-MERGE-EDGE + VUG-BREP-MERGE-COPLANAR; modelling lane; LEDGER SR1348)
Worktree /home/user/exec/vugmergeedge, branch exec-rmbp-vugmergeedge, cut c83fa0188 (measured: `git log --oneline -1`
= c83fa0188, `git status --short | wc -l` = 0).

ALIGN:
(a) CODEX §2: Vug (3D), "CAD viewing, editing, and CAM/Slicing"; this arc is the modelling core under it (a boolean's
    result has no topology the shape does not need). Plan VUG-CORE-AND-ANALYSIS-PLAN.md lane M (brep_core/**).
(b) BP-shape-2 / BP-handlers-4 / R104: ONE no_std + alloc core, unaos/libs/cad/brep_core (`#![no_std]`,
    `#![forbid(unsafe_code)]`, geom_core / sketch_core / mesh_core by path, src/lib.rs:40-41, Cargo.toml). No new crate,
    no new dependency, Cargo.toml / Cargo.lock untouched. The two callers are the two Vug faces, both through cores:
    vessels/vug-view (host) and unaos/crates/user-vug (UnaOS, at F2) link vugface_core, which replays the document with
    doc_core, which calls brep_core. The fns they reach, unchanged in signature:
      - `brep_core::union / difference / intersection(&Brep, &Brep, Tol) -> Result<Brep, Refusal>` (doc_core replay's
        combine and `boolean` statement): both faces then show the joined body with no seam line across a shared wall,
        one side face on stacked coaxial cylinders, and the pad joined from its own sketch drawn as the plain pad;
      - `Brep::resolve_face / resolve_edge(&Ref)` (doc_core's fillet / chamfer words): both faces show the fillet on
        the joined pad's vertical edge resolving to ONE edge and drawing the rounded body (today: a refusal line);
      - `brep_core::fillet`: both faces show the corrected refusal text where a degree-2 vertex still reaches it.
    Nothing lands outside the core: no vugface_core, vug-view, user-vug, doc_core/src, geom_core, sketch_core,
    volmesh_core or fea_core file; no kernel or unaos/crates file. Face-only lines: none.
(c) BP rows, each checked against the diff:
    BP-shape-2 kept (the capability is inside brep_core, the shared core); BP-handlers-4 kept (no face logic added
    anywhere); BP-vug-1 kept (every new number is f64; no f32); BP-vug-2 kept (every comparison takes the caller's Tol:
    same curve by bool.rs `curve_dist` <= tol.lin, same surface by surface::intersect(.., tol) == Coincident and normals
    by tol.ang, a closed circle's end by tol.lin; no new epsilon); BP-vug-4 kept (pure: a value in, a validated Brep or a
    named refusal out; no I/O, clock or global state); BP-vug-6 kept (no format touched; STEP drops the new `also`
    field the way it drops Names today, see NAMES); BP-shape-10 kept (no dependency). BP-vug-3 / -5 / -7 not touched.
    No BP invariant is new or changed: vug.md gets a §5 clause in the VUG-BREP-2 row (owed VUG-BREP-MERGE-COPLANAR ->
    BUILT by SR1348, with VUG-BREP-MERGE-EDGE), edited by exact substring.
(d) LAWS: §3 (one arc, commit on the executor branch only, ledger row the same commit, never stash / rewrite / push),
    §4 (Opus executor, host fixture only), §5 (verification by execution: closed forms measured then pinned, a go-red
    by mutation per rule, `cmd > log; echo rc` never a pipe on a verdict, a count with its sha), §8 R131 (this design
    before code); HEAD rules 16-21 (front gate, ALIGN, gates leg, ledger row shape, branch registry untouched).
    CHARTER: Vug (CODEX §2) — seam shared-core (brep_core, src/bool.rs's charter line 1).

THE THREE FACTS, MEASURED AT c83fa0188 (probe crate in my scratch dir, path deps on the tree, nothing in the tree
touched; output in probe.txt):
  The repro (doc_core tests/names.rs case (b) JOIN: a 40 x 30 pad e1 length 10, `extrude e2 sketch=s1 outer=l1
  dir=[0 0 1] length=5 as=join into=e1`): replay no failure, e2 V 12000.000000000005, 6 faces, 16 EDGES, 12 VERTICES
  (a box has 12 and 8: all four vertical edges are split at z = 5).
  FACT 1: vertex (40, 0, 5) has 2 incident edges, (40,0,0)-(40,0,5) and (40,0,5)-(40,0,10), the SAME Line
    {o (40,0,0), dir z}, each bounding faces [2, 3] = [operand 0 swept l1], [operand 0 swept l2]: two faces meet there.
  FACT 2: `fillet f1 on=e2 edges=[OP0] r=2` -> line 15 f1 AmbiguousEdge("edge [operand 0 [swept extrude l1]] [operand 0
    [swept extrude l2]]") (count 2 in names.rs's pinned assertion).
  FACT 3: either half's word (with its end rings) -> line 15 f1 Brep(Unsupported("fillet end vertex where more than
    three faces meet")), the false text, from fillet.rs:258-259 (`degree != 3` at degree 2).
  The same defect elsewhere, measured: a cylinder pad joined with its own circle extruded 5: V 3, E 4 (the seam line
  split at z = 5, t 0..5 and 5..10); a cylinder minus a box touching its bottom rim at one corner from outside: the bottom
  circle split into arcs t 0..pi/3 and pi/3..2pi (V 3, E 4); a 4-box minus a diamond prism touching its bottom front
  edge at one corner: V 9, E 13 (that edge split at x = 2).

MEASUREMENT OF THE CODE AT THE CUT (src/bool.rs unless named)
- `boolean` (:589-1079). 0 working vertices, a vertex of B within Tol.lin of one of A IS that vertex (:622-636);
  2 a vertex of one operand on an edge of the other splits the edge (:688-702: this is where (40, 0, 5), B's corner,
  splits A's vertical edge); 4 imprints (:848-876); 5 pieces (:808-846); 6 classify + `select` (:878-897); 6b (:899-952)
  erases an imprint every kept use of which is by pieces of ONE source face (own == 2 && other == 0) and re-splits that
  face, the re-merged piece inheriting its pieces' decisions; 7 sew and emit (:958-1008: `emap` mints result edges in
  first-use order over the kept subs' loops, `vmap` mints vertices with them, a flipped sub's loop reversed at :985);
  shells (:1010-1042), `manifold_vertices` (:1043, :1122-1192), solids, `validate` (:1077).
- 6b re-merges only pieces of ONE source face. It cannot merge two different faces (A's top and B's top across a shared
  wall: different source faces, different operands), and it never touches EDGES: the step-2 split of A's vertical edge
  at B's corner (40, 0, 5) survives as two edge pieces with the same two faces on both, so the vertex has degree 2.
- `face_subs` (:535-587), `split_planar` (:1196-1307, the 2D dart arrangement), `split_cylinder` (:1311-1440; its
  closure `side` (:1367-1410) builds the chain of pieces along one side of a uv cell, the cell loop assembled
  +u, +v, -u, -v and reversed with the face (:1412-1425)).
- `Sub` (:155-164) {k, src, surface, reversed, uv, loops, sample, normal}; `WEdge` (:138-144) {curve, t0, t1, v, name};
  `WVert` (:131-136); `kept: Vec<(Sub, bool)>` (:953, bool = flip).
- `curve_dist` (:369-381), `curve_param` (:383-392), `surface::intersect` (surface.rs:156: plane / plane Coincident for
  either normal, cylinder / cylinder Coincident when coaxial of equal radius), classify.rs `seg2` (:83), `area2` (:299),
  `plane_frame` (:67).
- names.rs: `Face::src` (topo.rs:276); resolution compares sources by EQUALITY: `present` (:698-705), `resolve_face`
  (:708-717, `faces[i].src == *s`), `resolve_edge_in` (:725-745, the sorted face-source pair `pair` == `k.faces`),
  `resolve_vertex_in` (exact rings). `Source` is matched EXHAUSTIVELY in doc_core/src/replay.rs:650-654 (`entity_of`),
  so a new `Source` variant would not compile without a doc_core/src edit (not this arc's file).
- topo.rs `Face` (:272-282) is built only by `Brep::add_face` (topo.rs:340-365); no struct literal of `Face` exists
  outside brep_core/src (content search of unaos/libs/cad, vessels, tools, handlers, unaos/crates: 0), so a new field
  is additive. fillet.rs keeps faces through `w.clone()` (:696), so a face field survives a fillet.
- fillet.rs:258-259: `if degree[v] != 3 { Unsupported("fillet end vertex where more than three faces meet") }`: the
  text is false for degree 2 (two edges, two faces). :294 is a different case (the neighbours' other faces differ) and
  stays. Readers of the text: doc_core tests/names.rs:512 only (the JOIN half this arc rewrites).

THE MECHANISM I EXTEND: bool.rs's own road, one new step between 6b and 7, on the SAME working structures (`kept`, `we`,
`wv`), so step 7 sews and mints the regularised topology exactly as it sews everything else. No second boolean pass,
no re-intersection, no re-classification, no geometry re-derived: a merged face keeps one of its parts' surfaces, a
merged edge keeps one of its parts' curves.

6c. REGULARISE (new, bool.rs), a loop of passes to a fixed point:
  pass (B) FACES, then pass (A) EDGES; repeat while a pass changed something. Each pass merges candidates found at the
  pass's start that are pairwise disjoint (a sub merges at most once per pass, an edge at most once per pass), so a pass
  never reads a sub or edge it has already rewritten; the outer loop does the rest. Bound: every productive pass
  removes at least one used working edge, so the loop stops within (used working edges + 1) passes; past that it
  refuses `Refusal::BadRef { what: "boolean regularise did not settle" }` (unreachable by that count; it is the bound
  the brief asks for, never a silent stop).
  When no candidate exists `kept` is untouched, so step 7 emits byte-for-byte what it emits today (bit-identity).

  (B) two kept subs S, T sharing at least one working edge (a piece in a loop of each) are merged when ALL hold:
    - S and T are not both wholly from the same single operand: a merged sub carries the set of (operand, source
      face) parts it is made of, and the pair is refused when both sets name only operand k. WHY: two faces of ONE
      operand on one plane, adjacent, are that operand's own topology (a sketch line the person split, an earlier
      non-regularised body); a boolean keeps it exactly as an extrude does (brief: extrude / revolve results are not
      regularised). Every case the brief names involves two operands, and a pair the boolean itself made of one
      source face is already 6b's;
    - the same surface: both planes with `surface::intersect` == Coincident and outward normals (the plane normal,
      negated when the sub's effective reversal (reversed != flip) is set) with dot > 0; or both cylinders (uv boxes),
      `intersect` == Coincident, axes in the same sense (z . z' > 0), the same effective reversal, the same u-range in
      S's frame (start within Tol.lin / r, spans within Tol.lin / r: a full cylinder needs both seams on one
      generator), and the v-ranges abutting within Tol.lin (one's v1 the other's v0 in S's axial coordinate);
    - the loops re-link:
      PLANE: every loop entry of both (a flipped sub's loops reversed with rev toggled, exactly step 7's transform)
      minus every entry whose edge is shared (an edge in both; an edge shared AND appearing twice in one sub refuses
      the merge); the rest followed by vertex: each start vertex must have exactly ONE outgoing entry and each chain
      must close. A vertex with two outgoing entries (a hole touching the outer loop at a vertex, a pinch, a
      non-manifold loop) is NOT merged: the two faces stay. The cycles are classified by classify.rs's `area2` of
      `seg2` pieces in the merged face's frame (S's plane frame, its effective orientation, as `sub_holds` builds it):
      exactly one positive cycle (the outer loop), every other negative (inner loops: a hole through either face stays
      one inner loop, a hole whose whole boundary was shared disappears, e.g. a plug filling a hole); any other count
      is NOT merged;
      CYLINDER: one loop each; the merged uv box is S's u-range and the union of the v-ranges; the loop is rebuilt by
      THE cell-loop builder of split_cylinder (below) from the union of both subs' pieces minus the shared ones; a
      builder refusal means NOT merged. Seams on different generators, partial u-ranges that differ, u-adjacent
      cylinder pieces (merging across a LINE) are NOT merged (left as two; the last is owed, see OWED).
    The merged sub: S's surface, k, src (S = the pair member whose lowest part is lower in (operand, source-face slot)
    order, so operand 0 when it contributed), uv (cylinder: the merged box; plane: None), its effective reversal with
    flip false, the re-linked loops, the union of both part lists. It replaces S in `kept`; T is removed.

  (A) a working vertex v used by exactly two distinct working edges w1 < w2 (counted over the kept subs' loops) is
    removed when ALL hold: neither edge is closed (v[0] != v[1]); each is used exactly twice; the multiset of subs
    using w1 equals that using w2 (the same two faces: a seam piece pair has the same face twice); the same curve:
    both lines or both circles, and w2's start, middle and end lie on w1's curve and w1's on w2's, each by
    `curve_dist` <= Tol.lin (three points of a circle fix it). The new working edge keeps w1's curve and name; with p,
    q the far ends of w1, w2: if w1 runs p -> v it runs p -> q over [w1.t0, t_q], else q -> p over [t_q, w1.t1],
    where for a line t_q = `curve_param(w1.curve, q)` and for a circle t_q = w1.t1 + (w2.t1 - w2.t0) (resp.
    w1.t0 - (w2.t1 - w2.t0)), so a circle whose two arcs meet again at p is one CLOSED edge p -> p of span TAU (q == p);
    a new end not within Tol.lin of its vertex (`curve.point(t)` vs q) is NOT merged. In every loop the adjacent pair
    (w1, w2) becomes one entry (new, rev of w1's entry): w1 traversed forward is the new edge forward in both cases.
    A pair not adjacent in a loop is NOT merged. THE SEAM-VERTEX CONVENTION (measured, probe: an extruded circle is ONE closed edge v [0, 0], t 0 .. 6.283185307179586, the seam line v [0, 1]; the rim-touch difference leaves arcs t 0 .. 1.0471975511965976 (v 0 -> 1) and 1.0471975511965976 .. 6.283185307179586 (v 1 -> 0), so re-merging at v 1 gives t 0 .. TAU on vertex 0, the seam vertex): a closed circle edge
    in this crate is one vertex at its t0 with t1 = t0 + TAU; a cylinder side's seam vertex carries the seam line
    besides the circle, so it has degree 3 and is never removed: re-merged circle arcs close on the seam vertex with
    the circle's own t range (0 .. TAU for an extrude).

  THE CELL-LOOP BUILDER (moved, not duplicated): split_cylinder's closure `side` and its four-side assembly (:1367-1425)
  become ONE fn `cell_loop(surface, uv, reversed, cand, we, tol) -> Result<Vec<(u32, bool)>, Refusal>` that
  split_cylinder calls per cell and (B) calls once for the merged box; the moved lines are byte-identical in effect (the
  same candidates in the same order give the same loop), so every cylinder split today is unchanged.

  7 (sew) gains only: a face's `also` (below) from its sub's part list; `fsrc` keeps the primary part. Everything else
  in 7 (CoEdgeCount, NotClosed, shells, manifold_vertices, solids, validate) runs on the regularised result unchanged.

NAMES (SR1331; decided: the LIFT RULE, no new word)
- topo.rs `Face` gains `pub also: Vec<Source>` (empty from `add_face`): the sources of the faces a boolean merged into
  this one. The merged face's `src` is its primary part's `Source::Operand { k, of }` (operand 0's when operand 0
  contributed); `also` holds every other part's `Operand { k, of }` and every part's own `also` wrapped in its
  operand (so a chain of booleans lifts too), sorted and deduplicated (canonical order); an unmerged face's `also` is
  its source face's `also` wrapped the same way (empty for every face today).
- names.rs: ONE predicate `answers(face, s) = face.src == *s || face.also.contains(s)` replaces source equality in
  `present`, `resolve_face`'s Ref::Face filter, and `resolve_edge_in`'s face-pair filter (an edge matches when its
  two faces answer the pair's two sources in either order: with every `also` empty this is exactly today's sorted-pair
  equality). Minting is unchanged (a face mints its `src`). Vertex rings stay exact (owed, below).
- WHY THIS AND NOT `[merged src src ...]` (measured, not argued): (1) `Source` is matched exhaustively in
  doc_core/src/replay.rs:650-654, so a new variant needs a doc_core/src edit this arc may not make (a STOP); (2) the
  SR1339 headline test, two boxes sharing a wall, a reference to the shared-wall top face minted on the union, then the
  second box moved so it no longer touches: under the merged word the reference names a source on no face after the
  move (`SourceGone`, its fillet `Upstream`), under the lift rule it is operand 0's `[operand 0 ...]` and resolves to
  operand 0's top. WHAT THE REFERENCE SHOULD DO, stated: follow the body the feature was joined INTO (operand 0) when
  the shared wall goes away, never jump to the other body's top; a reference minted on the other box's top while apart
  (`[operand 1 ...]`) resolves to the merged top once they touch, and to that box's own top again after they part.
  An EDGE word minted on the merged body between the merged top and the second box's far side names `[operand 0 top]`
  and that side: after the boxes part no edge has that pair, so it refuses `NoSuch` by name (the edge it named is
  gone: honest, never the nearest survivor). (3) No word changes, so every reader, older or newer, reads every word
  this build writes; there is no older-reader case to run.
- STEP (step_core) does not carry `also`, as it does not carry Names today (VUG-STEP-NAMES owed): unchanged.

fillet.rs:258-259: `degree != 3` splits: `> 3` keeps "fillet end vertex where more than three faces meet" (true);
`< 3` says "fillet end vertex where only two faces meet" (degree 2: a vertex inside a run of one curve). After (A) no
boolean result reaches it; a hand-built or imported body with such a vertex still does (tested by a hand-split edge).
:294 unchanged.

EXTRUDE / REVOLVE are NOT regularised (build.rs untouched): a sketch line the person split in two is their topology;
by the operand rule above a boolean keeps it too. Owed if wanted: VUG-BREP-MERGE-SKETCH (stated in the row).

WHAT I WILL NOT DUPLICATE: no second boolean / classification / intersection pass; no second planar arrangement (a
merge that would need angular ordering at a vertex is refused, never arranged); no second cylinder cell-loop builder
(moved into one fn); no second notion of "same surface" (surface::intersect's Coincident) or "on a curve" (curve_dist);
no new Source word; no epsilon (Tol only); no face, document or kernel line.

FILES AND THE SHAPE OF EACH CHANGE
- unaos/libs/cad/brep_core/src/bool.rs: step 6c `regularise` (+ `merge_faces`, `merge_edges`, the loop re-link and
  the closed-circle span) between :952 and :953; `cell_loop` moved out of split_cylinder; `Sub` gains `parts`; step 7
  sets `also`; the module doc's road gains 6c and its Names paragraph the lift rule.
- unaos/libs/cad/brep_core/src/topo.rs: `Face::also` (+ `add_face` sets it empty); module doc line.
- unaos/libs/cad/brep_core/src/names.rs: `answers` and its three uses; module doc lines.
- unaos/libs/cad/brep_core/src/fillet.rs: the :258 text split.
- unaos/libs/cad/brep_core/src/lib.rs: the VUGMERGEEDGE paragraph in the crate doc (no new pub item: `also` is a field).
- unaos/libs/cad/brep_core/tests/merge.rs (new), tests/coincident.rs and tests/bool.rs (pinned counts re-stated,
  before / after below), tests/fillet.rs (the degree-2 text).
- unaos/libs/cad/doc_core/tests/names.rs case (b) JOIN half ONLY (granted); doc_core/tests/flush.rs only if a pinned
  face count moves (predicted: none; THROUGH_FLUSH 7 and the skin 8 merge nothing).
- unaos/libs/cad/README.md brep_core row; docs/dev/LEDGER.md row SR1348 at the end; docs/dev/blueprint/vug.md the
  VUG-BREP-2 row clause; docs/dev/evidence/wave36-seat/vugmergeedge/ (this design, logs, go-reds, gates, ledger-check).
Public API added: the field `brep_core::Face::also: Vec<Source>`. No fn signature changes. Refusal names: ADDED
`Unsupported("fillet end vertex where only two faces meet")`, `BadRef { what: "boolean regularise did not settle" }`
(unreachable bound); REMOVED none (the "more than three" text stays for degree > 3).

PINNED COUNTS THAT CHANGE (predicted from the code; each re-stated with its closed form; volumes and areas UNCHANGED to
PIN_V / PIN_A 1e-14):
  coincident.rs walls(): full wall 10 -> 6 (the 2 x 1 x 1 box); partial wall 12 -> 10 (the octagon prism: 8 sides + 2);
    L 11 -> 8 (an L prism: 6 sides + 2).
  coincident.rs coaxial: stacked (same seam) 4 -> 3 (one side face, one seam edge); seams 1 rad apart 4 -> 4 (NOT
    merged: the seams differ; stated in the test); cylinder union coaxial (overlapping) 4 -> 3.
  twin pockets 16 -> 15 (one floor; walls = the 8 sides of the union footprint); two notches 10 -> 8 (an L prism).
  all-four fixture: the L operand 12 -> 10 (its xz profile is an 8-gon); A u B 14 -> 8 (a 6-gon profile prism).
  FACES_AB_BA (commutativity): hole (6, 8), pocket (6, 7), notch (6, 9) -> all (6, 6): the table empties; A u B and
    B u A now have the same face count for every pair.
  names: kept_fragments_carry_the_operand_they_were_kept_from: B's L-shaped bottom rest is now merged into A's bottom,
    so `[operand 1 bottom]` resolves (lift) to the SAME face as `[operand 0 bottom]`: assert_ne -> assert_eq.
  tests/bool.rs coplanar_union_keeps_one_skin 12 -> 10.
  Unchanged (no merge): hole 7, pocket 8, box boss 11, cylinder boss 8, notch 9, overhang 12, open slot 10, rebate 10,
    chain (a) 8 / 13, chain (b) 12, cylinder minus / common coaxial 3, identical boxes 6.
  doc_core names.rs case (b) JOIN, before / after:
    before: OP0 refuses AmbiguousEdge count 2; the halves z 0..5 / 5..10 each resolve; each half's fillet refuses
            Unsupported("fillet end vertex where more than three faces meet");
    after:  the joined body has ONE edge (40, 0, 0)-(40, 0, 10) and no vertex at (40, 0, 5); word_at mints OP0 for it;
            OP0 resolves; f1's V = 12000 - (4 - pi) 10 within VOL_PIN; the half words (with end rings) now refuse by
            name (NoSuchEdge: their rings name a vertex that is gone), asserted.

TESTS (brep_core tests/merge.rs, new; every reference a closed form named in the comment; tolerances measured on the
first run, then pinned):
  1 the repro at the brep level (the pad and its own sketch extruded 5, joined): 6 faces, 12 edges, 8 vertices, no
    vertex at (40, 0, 5); the (40, 0) edge resolves by its face pair; fillet r 2 -> V = 12000 - (4 - pi) 10.
  2 walls: full / partial / L to 6 / 10 / 8 faces, V and A as before, validate, tess watertight (chi 2), mesh volume
    within chord x area; the full wall equals the 2 x 1 x 1 box in V, E, F (8, 12, 6).
  3 coaxial: stacked same seam 3 faces, one seam edge z 0..7, V 28 pi, A 36 pi, watertight; seams 1 rad apart 4 faces
    (stated: not merged); overlapping union 3.
  4 a flush boss keeps its rim: box boss 11 and cylinder boss 8 faces, the rim edges between plate top and boss sides
    present (4 lines / 1 circle).
  5 a hole through a merged face stays one inner loop: (plate with hole) u (plate beside it) -> one top with one inner
    loop, one bottom with one; and (A u B) - cylinder through the merged top -> the same counts; V = 2 boxes - pi r^2 t.
  6 a plug filling a hole of its own radius, flush both ends: the box (6 faces, 12 edges, 8 vertices, V = box).
  7 rule (A) on a closed circle: the cylinder minus a box touching its bottom rim at one corner from outside: the
    cylinder exactly (3 faces, 3 edges, 2 vertices, every edge's t range and the mass bits equal to the operand's), the
    bottom circle one closed edge on the seam vertex, t 0 .. TAU.
  8 the line case on a box: a 4-box minus a diamond prism (a square turned 45 degrees, z -2..0) touching its bottom
    front edge at one corner (2, 0, 0) from outside: the box (V, E, F = 8, 12, 6; mass to PIN).
  9 bit-identity of every boolean that needs no merge: tests/bool.rs's five non-coincident fixtures plus hole, pocket,
    box boss, cylinder boss, notch, stacked-seams-apart: V / E / F counts and the volume, area and centroid BITS equal
    to the values the probe measured at c83fa0188 (probe.txt BITS lines: e.g. cube minus cube 16 / 24 / 11, volume 0x401c000000000000, area 0x403bfffffffffffe; box boss 16 / 24 / 11, 0x40c837fffffffffe, 0x40af180000000001).
  10 idempotence: R = the full-wall union; union(R, R), intersection(R, a box containing R) and union(R, a far box)
    leave R's faces / edges / vertices and mass bits as they are (a regularised body has nothing left to merge).
  11 commutativity (coincident.rs's table, emptied) and the five rigid motions (coincident.rs's, unchanged: the face
    counts above in every frame).
  12 names (the lift rule): the shared-wall top reference minted on the union resolves to operand 0's top after the
    second box moves off (and B's top is its own `[operand 1 ...]`); B's top reference minted apart resolves to the
    merged top once they touch; B's top / far-side edge word minted apart resolves once they touch; the merged body's
    edge word between the merged top and B's far side refuses NoSuch after they part; the merged face's `also` is
    exactly [operand 1 B-top] (canonical).
  13 fillet text: a box with one vertical edge split by a hand-added vertex validates; a fillet on either half refuses
    Unsupported("fillet end vertex where only two faces meet"); the union road never produces such a vertex (test 1).
  GO-REDS (logged, file restored byte-identical by sha256): (A) disabled -> tests 1, 7, 8 red; (B) disabled -> 2, 3, 5,
  6 red; the fixed point cut to one pass -> the all-four union's y = 0 face stays two (A's face meets two B pieces that
  only one pass can merge one at a time) -> coincident.rs all-four red; the name rule (`answers` exact) -> 12 red;
  the no_std proof (`std::println!` in bool.rs) -> `cargo check -p brep_core --no-default-features` red.
GUARDS: baseline at c83fa0188 (the eleven cad crates + vug-view, --offline --locked --no-fail-fast, private target,
measured: EXIT 0, 652 passed 0 failed 0 ignored, 80 binaries, names in names-before.txt); after: name sets identical apart from the added tests; the cube PNG sha256
ca3c101ed7c4857bbc9e1456254d372ef06ecd11c63955bbf1d6d1f6f37fa1b2 equal; `cargo check -p brep_core
--no-default-features` rc 0; `./arroyo gates` (deps the one known red); ledger-check RED count before and after, my row
adding none; docs/dev/exec-branches.txt untouched.

OWED (stated in the row): VUG-BREP-MERGE-UCYL (u-adjacent cylinder pieces across a line, a seam to choose),
VUG-BREP-MERGE-SEAMS (co-cylinder faces with seams on different generators: re-seat one seam), VUG-BREP-MERGE-SKETCH
(extrude / revolve and one operand's own split faces, if wanted), VUG-BREP-MERGE-VERTEX-LIFT (vertex rings through a
merged face's `also`).

SEAT VERDICT (verbatim first line): MEASURE: PASS — one new step on the boolean's own working structures (no second pass, no re-intersection), the two rules stated with every not-merged case named, the cell-loop builder moved not copied, and the lift rule chosen on the right evidence (a merged word would need a doc_core/src edit and would go SourceGone when the bodies part; the lift follows the body the feature was joined into). The operand rule (a boolean keeps an operand's own split) is accepted and owed as you name it. Conditions 1-7 (the lift rule never picks silently, with a round trip over every fixture; the parting test through doc_core; merged bodies mesh and draw; the not-merged cases in one table; the 6c passes and merges printed, wall time before / after, determinism; every changed count listed before / after; the new facts for vugfacecut's pinned test).

AS BUILT, ONE TIGHTENING OF THE PASSED OPERAND RULE (found while writing the left-as-two fixture, reported): "not both
wholly from one operand" let a person's own split be erased in a chain (A's split front: pass 1 merges A's second front
with B's front, pass 2 would then merge A's first front into that mixed face). Built instead: a shared edge that is a
piece of ONE operand's own edge between two of that operand's faces, one in each sub, is never removed (bool.rs
`merge_pair`, the `own` table built from the step-5 piece rows). It covers the passed rule's case and the chain;
tests/merge.rs left_as_two_one_operands_own_split_faces pins it (two fronts, 7 faces). The fillet degree-2 text test
is in tests/merge.rs (not tests/fillet.rs).
