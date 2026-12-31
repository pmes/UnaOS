# VUGSTUDYLIFT — design (executor vugstudy, tip 8b8eb03c1, branch exec-rmbp-vugstudy, ledger SR1386..SR1388)

## ALIGN
(a) CODEX §2 Vug (3D); Peter 2026-12-03 "designs can be tested in software": a study must follow the design as it
changes. Seam shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104: the rule lives in ONE place, brep_core's resolver (src/names.rs), which doc_core,
fea_core (via volmesh_core) and the faces (via doc_core, F4) all reach; no copy elsewhere. No face, kernel or
unaos/crates file. No new crate, no new dependency.
(c) Kept, checked against the diff: BP-shape-2, BP-handlers-4, BP-vug-1, BP-vug-2 (resolution stays exact equality,
no Tol), BP-vug-4 (pure), BP-vug-6 (the document's text untouched: the lift is in the resolver). vug.md: the VUG-BREP-1
row's VUG-BREP-NAMES clause gains the lift and the piece word (a new invariant), VUG-BREP-NAMES-SPLIT marked built
for words, in place.
(d) LAWS §3, §4, §5, §8; R131; R143 (by name while building, brep_core and doc_core full suites once at SR1388).

## Measured at 8b8eb03c1
- Wrapping: `bool.rs:1060-1076` — every kept face keeps its operand face's generator `Name` and gets
  `src = Operand { k, of: <that face's src> }`, `also` the merged parts' sources each in its operand (SR1348).
  `pattern.rs:141-200` — instance k>=1's faces are `Instance { k, .. }`, and after each instance's boolean the operand-0
  wrapper is stripped again (`unwrap0`), so the target's faces keep ONE `[operand 0 ..]` level per document statement.
- The only lift today: `answers` (`names.rs:576`, a face answers its `src` or any `also`, SR1348). Resolution:
  `resolve_face` (`names.rs:767`): `Ref::Name(n)` by exact generator Name over all faces; `Ref::Face(s)` by `present`
  (`names.rs:756`: some face answers s, else `SourceGone`) then `one` (exactly one answers, else `NoSuch` /
  `Ambiguous { count }`). `face_ref` (`names.rs:709`) mints `Ref::Name` for a `Source::Name` face, else `Ref::Face(src)`,
  and refuses `Ambiguous` when another face shares the src.
- So, correcting the premise: an INDEX word (`[extrude cap_start 0 0]`) survives a boolean (Names are kept) and breaks
  only when another face takes its Name (a joined boss's cap: `Ambiguous` 2); a SOURCE word (`[swept extrude l2]`)
  breaks on ANY boolean (`SourceGone`: its face is now `[operand 0 [swept extrude l2]]`).
- The chain: replay records none; it is IN the sources. Every road that stands in a body puts that body at operand 0:
  combine `settle(&base, &tool)` (`doc_core/src/replay.rs:1055`), `boolean` `a` (`:1086`), pattern target (`:1163`,
  operand 0, unwrapped per instance), mirror `as=join` (`:1209`). A study's body is always the operand-0 lineage (the
  reader refuses a study of a consumed body, `Consumed`). "The body the word was written for" = that lineage.
- Split: the slot test `names.rs:340-370` (brep_core tests/names.rs `a_slot_cut_clean_through_refuses_its_split_faces_by_name_and_names_the_rest`)
  pins that both pieces share one src and `face_ref` refuses them: today the fix card's candidate list
  (doc_core `minted_faces`) OMITS both pieces (measured in SR1370's PIN_FIX: the groove card lists neither top
  piece). That is the defect: no writable word for either piece.

## The rule (brep_core `resolve_face` only; edges and vertices unchanged, owed VUG-BREP-NAMES-EDGE-LIFT)
Strict first, exactly today's rule. The lift is tried ONLY when strict finds nothing for a source word, or several for
an index word, so every word that resolves today resolves to the same face (no existing outcome moves except the
refusals listed below).

`strip0(s)`: remove every OUTER `Operand { k: 0, .. }` wrapper. A face lift-answers a source word `s` when
`strip0(face.src) == strip0(s)` or the same holds for an entry of `face.also`. Only k = 0 is peeled: operand 0 is the
body's own lineage; peeling k = 1 would let a tool face (or a pattern instance) stand in for the body's.

| word form | what happened to the face | answer |
|---|---|---|
| source `[swept extrude l2]` (or any non-operand source) | body became operand 0 of one or more booleans / patterns / joins | the one face lift-answering it (`Operand{0, ..Operand{0, l2}}`) |
| source | the boolean split it | `Ambiguous { count }` (as today), each piece now has a distinct piece word |
| source | the boolean removed it | `SourceGone` (as today) |
| source | a tool face also carries the same entity (two features swept from one sketch entity) | only k=0 lineage is peeled: the tool's `[operand 1 ..]` never answers; ambiguity only within the body |
| operand form `[operand 0 [swept extrude l2]]` | a further boolean (`[operand 0 [operand 0 ..]]`) | resolves (peel) |
| operand form `[operand 0 ..]` | the boolean was REMOVED (the body plain again) | resolves: `strip0` both sides. Sound: operand 0 IS the body; the word named the body's own face |
| operand form `[operand 1 [swept extrude c1]]` (a tool's face) | a further boolean | resolves (`Operand{0, Operand{1, c1}}`, outer k=0 peeled) |
| operand form `[operand 1 ..]` | the boolean removed / the tool became `as=new` | `SourceGone`: NOT sound to peel k=1 (the tool is another body then) |
| index `[extrude cap_end 0 0]` | one face carries the Name | as today |
| index | several (a boss's cap, a cutter side): | lineage filter: keep the faces whose `strip0(src)` is not `Operand{k>=1}`; exactly one -> it; else `Ambiguous` with the lineage count |
| index | none | `NoSuch` (as today) |
| piece `[piece <src> [<ring>]]` (NEW) | — | the faces answering `<src>` (strict, then lift) whose ring (the sorted distinct sources of their edge-adjacent faces) equals `<ring>` element-wise under `strip0`; exactly one |

Split (owed VUG-BREP-NAMES-SPLIT, the word half): new `Ref::Piece { of: Source, ring: Vec<Source> }` and
`Brep::piece_ref(slot)` minting it (only when it resolves back to the slot). `face_ref` is UNCHANGED (the slot test
keeps passing: a split piece's src alone stays `Ambiguous`); doc_core's fix-card candidates use `face_ref`, else
`piece_ref`, so a groove card offers two DISTINCT, writable words. Word grammar in names.rs's one reader / writer.

Writer (4): a study word that resolved by lift stays AS WRITTEN, byte-identical (the document's rule: an untouched
statement is untouched; `upgrade` is not extended). The lift is resolution-time only.

## Also (6)
(a) `StudyFault::Mesh` sentences: every volmesh refusal naming a brep Id (`UnsupportedSurface { face }`,
`UnsupportedCurve { edge }`, `SharpEdge { edge }`, `SharpFaceCorner { face, vertex }`, `NotSwept { id }`) names the
face / edge / vertex by its word (`face_ref`/`piece_ref`, `edge_ref`, `vertex_ref` on the study body, spelled with the
document's ids); pinned for UnsupportedSurface (a revolved cone cut by a hole) and SharpEdge (a triangular prism cut by
a hole).
(b) The SR1370 lock slip recurs whenever a commit stages paths by name after a manifest change. From now on, before
every commit: `cargo metadata --offline --locked --format-version 1 > /dev/null; echo rc=$?` (rc 0 or STOP) and
`git status --short Cargo.lock` empty AFTER the commit; both quoted in each commit body.

## Proof (5), doc_core tests/study_lift.rs, by name; each with a go-red
The SR1371 cantilever (10 x 10 x 100, h 10/3, `quarter=4`), support `kind=fixed face=[extrude cap_start 0 0]`, a
roller `face=[swept extrude s1l4]` (the x = 0 side: a SOURCE word), load `face=[extrude cap_end 0 0] force=[0 -100 0]`.
Then, words AS WRITTEN (the test asserts the statement text is byte-identical):
1. a hole r 2 cut through the web along y at z = 50: every statement resolves, the study solves; the tip mean
   deflection is LARGER than the plain bar's (removing material cannot lower compliance; the load is the only work
   term) and the peak nodal von Mises on the z in [45, 55] band is at least the net-section bending stress
   M c / I_net = 5000 x 5 / ((10 - 4) 10^3 / 12) = 50 MPa (a floor: the hole only concentrates it).
2. a boss joined on the top (y = 10): resolves (the index word `[extrude cap_end 0 0]` now shared with the boss's cap,
   chosen by lineage), solves, the tip deflection SMALLER (adding material).
3. the hole patterned three times along z: resolves, solves, deflection larger than one hole.
4. a cut that removes the tip face: `NoSuchFace` (index word) at the load's line ONLY, every other statement resolves.
   The same with the load on a source word: `SourceGone`.
5. a groove across the root face: `AmbiguousFace` with two DISTINCT piece words; the document with either word
   written in replays and solves.
Go-reds: the lift disabled (cases 1-3 fail), the lineage filter disabled (case 2 fails), `piece_ref` not used for
candidates (case 5 fails). brep_core tests/lift.rs: every table row above at the brep level, with a go-red.
Pins that will move (named before the commit, test names unchanged): doc_core tests/study.rs `PIN_FIX` and its
assertions — the cutter-shared index word `[extrude side 0 0]` resolves by lineage (was `AmbiguousFace` 2); the
pre-boolean word `[swept extrude s1l4]` resolves by lift (was `SourceGone`); the groove card lists two piece words.

## Commits
1. SR1386 brep_core: the lift (strip0), the index lineage filter, `Ref::Piece` + `piece_ref` + its word; tests/lift.rs.
2. SR1387 doc_core: candidates through `piece_ref`; `StudyFault::Mesh` words; tests/study.rs pins updated (named);
   StudyFault test.
3. SR1388 doc_core tests/study_lift.rs (the proof); full suites of brep_core and doc_core once; `cargo test --no-run`
   for every crate that links brep_core (step_core, volmesh_core, fea_core, vugface_core, vug-view, tools).
## NOT built
Edge / vertex lift (owed VUG-BREP-NAMES-EDGE-LIFT); rewriting words (`upgrade`); topology or boolean code; the face.
