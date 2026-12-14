# SR1387 VUGSTUDYLIFT: the fix card offers each piece by its own word, and mesh refusals name entities by word

Branch exec-rmbp-vugstudy, commit 2 of 3. doc_core only (src/replay.rs, src/lib.rs, src/study.rs; tests/study.rs).

## Condition 4: a split face's card is a person's choice

`Fault::AmbiguousFace` gains `choices: Vec<FaceChoice>`. Each choice has:
- `word`: the face's source word, else its piece word (`Brep::piece_ref`); None when no word tells it apart;
- `area`: in mm^2, from the tessellation at 0.01 mm chord, which is exact on a planar face with straight edges;
- `touches`: the words of the faces it shares an edge with that the other choices do not.

`minted_faces` (the body's other words) falls back to the piece word the same way. Measured and pinned, with the
groove across the plate's top (doc_core tests/study.rs PIN_FIX, line 24):

    choose one: [piece [operand 0 [extrude cap_end 0 0]] [touch ... [operand 1 [swept extrude s3l4]]]] (800.0 mm^2,
    touches [operand 0 [swept extrude s1l4]], [operand 1 [swept extrude s3l4]]) or [piece ...] (800.0 mm^2, touches
    [operand 0 [swept extrude s1l2]], [operand 1 [swept extrude s3l2]]); the body's other faces are ...

When every choice's word is None (two pieces with one source and one ring), the card says: "they have one source and
touch the same faces, so no word tells them apart: change the model so they differ, or name another face". No
document reaches that case (SR1386 shows why); the brep-level fixture is in brep_core tests/lift.rs.

`Fault::NoSuchFace` gains `unsplit: Option<String>`. A piece word whose source is one face again (the groove that
split it is removed) reads: "the piece [..] is not split off any more: its face is one face again,
[extrude cap_start 0 0]; its faces are ..." (pinned in SR1388's study_lift.rs PIN_UNSPLIT).

## Condition 6a: `StudyFault::Mesh` sentences name the body's entities by word

`mesh_fault` maps these volmesh refusals to document words through `Brep::find`, then face_ref / piece_ref, edge_ref
and vertex_ref, spelled with the study's entity ids: `UnsupportedSurface { face }`, `UnsupportedCurve { edge }`,
`SharpEdge { edge }`, `SharpFaceCorner { face, vertex }` and `NotSwept { id }`. Pinned (tests/study.rs PIN_MESH,
test `a_mesh_refusal_names_the_bodys_entity_by_its_word`):

    study t1 (line 21) did not mesh: SharpFaceCorner: the face [operand 0 [extrude cap_start 0 0]] has a 26.57 degree corner at the vertex [vertex [operand 0 [extrude cap_start 0 0]] [operand 0 [swept extrude s5l1]] [operand 0 [swept extrude s5l2]]], under 60
    study t1 (line 23) did not mesh: SharpEdge: the faces at the edge [edge [operand 0 [extrude cap_start 0 0]] [operand 0 [swept extrude s5l4]]] meet at 65.00 degrees, under 90

No document reaches `UnsupportedSurface` or `UnsupportedCurve`. The general road meshes only boolean bodies, and
brep_core refuses those booleans before any mesh. Measured on three fixtures:
- a cut that reaches a cone face: "section on a cone, sphere or torus face";
- a join under a frustum, clear of its cone: "classification against a cone, sphere or torus face";
- a bore leaving a prism through its slanted face: "oblique section of a curved face".

So the two are mapped the same way and not pinned. NotSwept occurs only on the swept road, which the study takes only
for a bare sweep.

Go-red: with the SharpEdge and SharpFaceCorner arms off, the test fails on "face Id(11) has a 26.57 degree corner at
vertex Id(4)" (sr1387-gored-6a.txt).

## Condition 6b

Before the commit, `cargo metadata --offline --locked --format-version 1` returns rc 0. After it, `git status --short
Cargo.lock` is empty. No manifest changed in this arc.

## Pins moved (named in the SR1386 list)

doc_core tests/study.rs PIN_FIX: the groove card (line 24) now offers the two pieces by their piece words with their
hints, where SR1370's card offered neither. The test asserts two distinct words.

## Runs by name

doc_core tests/study.rs: 5 passed (the 4 at SR1386 and the new 6a test). The piece-word go-red (the fix card
without piece words) fails the fix-card test, both choices `word: None` (sr1387-gored-piece.txt).
