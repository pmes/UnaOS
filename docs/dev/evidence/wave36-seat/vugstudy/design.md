# VUGSTUDY — design (executor vugstudy, cut 4a64b98b8, branch exec-rmbp-vugstudy, ledger SR1364..SR1366)

## ALIGN

(a) CODEX §2: Vug (3D), "CAD viewing, editing, and CAM/Slicing" (docs/CODEX.md:45); Peter 2026-12-03 adds "materials
analysis so that designs can be tested in software". A study is part of the design: Vug's, seam `shared-core`.

(b) BP-shape-2 / BP-handlers-4 / R104: the capability lives in the existing no_std + alloc cores under unaos/libs/cad/,
forbid(unsafe_code), geom_core by path, no new crate: brep_core owns the durable name (`Ref`, `Brep::resolve_face`,
`face_ref`; untouched), volmesh_core tags against a body, fea_core selects by `Ref`, doc_core holds and replays the
study. No line lands outside the cores in this arc: no face file, no kernel file, no unaos/crates file. The two callers
are `vessels/vug-view` (host) and `unaos/crates/user-vug` (UnaOS, at F2), BOTH through `vugface_core` at F4 (not this
arc). What F4 calls on BOTH faces and what each shows:
- `doc_core::replay` / `replay_with` -> `Replay::studies: Vec<StudyOut>` (NEW): the study rows (id, body, material id,
  h, elements, budget, each support / load with its line and face word) -> the study panel.
- `Replay::failures` with `Fault::NoSuchFace` / `AmbiguousFace` (NEW, the `NoSuchEdge` / `AmbiguousEdge` shape with
  candidate words) and the existing `SourceGone` / `WrongKind` at a support / load line -> the fix card.
- `doc_core::solve_study(&StudyOut, Tol) -> Result<Solved, StudyFault>` (NEW), run off the UI thread -> the von Mises
  field on `Solved.mesh`, worst point, factor of safety, estimate, balance (fea_core's `StudyResult`, unchanged); a
  `StudyFault` names the statement line it is about.
- a picked face: `Brep::face_ref(slot)` (exists) + `doc_core::face_word(&Doc, &Ref)` (NEW, the one `spell_word`) -> the
  `face=` word of a new support / load statement, written through doc_core's existing `apply`.
- `VolMesh::face_ref(Id)` (NEW) -> the word labelling a face's result (MeshTooCoarse, RollerEdge carry the face `Id`).

(c) BP rows kept, each checked against the diff:
- BP-shape-2: no new crate; new deps only among cad cores by path (doc_core -> volmesh_core, fea_core, material_core;
  fea_core -> brep_core, already its transitive dep through volmesh_core). Root Cargo.toml unchanged (no member added);
  Cargo.lock as cargo writes it.
- BP-handlers-4: every changed crate stays no_std + alloc, both faces link via vugface_core; `cargo check -p <crate>
  --no-default-features` for volmesh_core, fea_core, doc_core with a go-red.
- BP-vug-1: f64 throughout; no f32 added.
- BP-vug-2: no new epsilon; name resolution is exact equality (brep_core's, no Tol); every geometric comparison keeps
  the caller's Tol (unchanged code paths).
- BP-vug-4: pure: replay and `solve_study` take values and return values or named refusals; no I/O, no clock; the
  material library is material_core's builtin data (no file).
- BP-vug-6: the document stays text, one statement per line, diffable; new verbs inside version 1; an older build
  refuses them `UnknownVerb` (the SR652 / SR1351 precedent).
- BP-vug-3, BP-vug-5, BP-vug-7: untouched (no Make, scan or Proposal code changed; `apply` / `verify` take the new
  statements through the existing reader road unchanged).
- BP-vug sheet clauses: a NEW invariant (a study face is a brep_core `Ref` resolved by the one resolver against the
  body the mesh carries; a study lives in the document): one clause added in place to line 7 (the volmesh_core /
  fea_core parenthetical) and one to the VUG-DOC row (line 40). No row added; vug.md stays 52 lines.

(d) LAWS: §3 (ledger rows, the blueprint as front gate, commit shape, never stash / push), §4 (an executor builds and
proves its own fixture, no battery: R38; R143 one run per tree), §5 (verification by execution, go-red by mutation, a
pipe launders the verdict), §8 (R131: measure twice, cut once). R104: cores inserted, faces untouched.

## 1. Measured: what `Name` is today (at 4a64b98b8)

| core | type / site | created | consumed as a selector |
|---|---|---|---|
| brep_core | `Name { op, role, a, b }` (topo.rs:66), Copy, profile loop / segment INDICES | add_vertex / add_edge / add_face (topo.rs:175 / 181 / 189), build.rs:183 `nm`, bool.rs sections, fillet.rs, step import | `edges_named`, `Ref::Name` exact rule |
| brep_core | `Face::src: Source` (topo.rs:121), `Face::also` (:130), `Ref` (names.rs:98), `face_ref` (:709), `resolve_face` (:767, refuses `SourceGone` / `NoSuch` / `Ambiguous{count}` / `WrongKind`), word form `Ref::to_word(_with)` / `from_word(_with)` (:503-525), lift rule `answers` (:576) | extrude / revolve / boolean / fillet / pattern / mirror | doc_core edge words only (no analysis consumer) |
| volmesh_core | re-exports `Name` (lib.rs:73); `BoundaryTri { name, face: Id, src }` (lib.rs:395) | swept road tag.rs:95: the four fields matched on volmesh's OWN replay of the sweep (tag.rs:89), Id of that replay; general road general.rs:758: `bf.name`, `bf.id` of the caller's body | — (it tags) |
| volmesh_core | `FaceSize { name: Name, h }` (lib.rs:135), `Refusal::NoSuchFace { name }` (lib.rs:266); `SweptMesh.body` (lib.rs:425) the replay | caller | size.rs:199 (first face with that Name), surface.rs:296 (exact Name) |
| fea_core | `Support` / `Load` `face: Name` (study.rs:82-100, 124-133, Copy) | caller (tests: `bench::name_where`) | `Active.faces: Vec<(Name, nodes)>` (study.rs:296), `tris_named` (support.rs:400), `frames` (:423: `NoSuchFace`, `LoadOnSupport` by Name), roller edges (:343, :359, RollerEdge.roller / free :302), `coarse` (coarse.rs:69-76, MeshTooCoarse.name), `richardson` ties (richardson.rs:146), `cylinder(mesh, Name)` (cylinder.rs:212-233), `bearing_pressure(mesh, Name)` (load.rs:229-244), FeaError `name: Name` (lib.rs:125-151, Display lib.rs:169 `name_words`) |
| doc_core | `Stmt::Fillet / Chamfer edges: Vec<Name>` (index form), `Stmt::Referenced` (source words as text); `Fault::NoSuchEdge` / `AmbiguousEdge` / `SourceGone` / `WrongKind` (replay.rs:37-90) via `name_fault` (replay.rs:680); faces swept from `restamp`ed profiles (replay.rs:654) so a swept face's source entity is the declaring statement's index | reader `edge_words` (lex.rs:1285) | the fix card (vugface_core journal.rs:1033, :1327-1341) |

The defect, measured: an old `Name` holds indices, so after a boolean two faces can carry one Name (fea_core
tests/general_bracket.rs:24-35 renames operand 1's faces `a += 100 k` by hand to make the study's faces unique) and a
face the boolean keeps from the cutter carries the cutter's generator Name, which collides with operand 0's. Every
fea_core selector is `b.name == face` (first-or-all match, no ambiguity check).

Decision: ONE name type, brep_core's `Ref` (face kind: `Ref::Face(Source)` or the index form `Ref::Name`), resolved
ONLY by `Brep::resolve_face`. fea_core does not depend on doc_core (brep_core's names suffice); doc_core keeps its words
as text and spells them with the existing `spell_word`.

## 2. The mechanism (part 1, NAMES; SR1364)

volmesh_core:
- `VolMesh` gains `pub body: Brep`: the body the boundary was tagged against; `BoundaryTri.face: Id` is a face Id OF
  THAT BODY on every road. `BoundaryTri.name` is DELETED (no consumer can select by the old name; `src` stays).
  `SweptMesh.body` is deleted (it is now `mesh.body`; no caller outside the crate reads it, measured).
- Swept road (`mesh_sweep_sized`): `mesh.body` = the replay (as before). `mesh_body_sized` taking the swept road tags
  against the CALLER's body: each replay face is mapped to the caller's face with the same (Name, surface) (the
  multiset match `check_names` already proves, tag.rs:115) and the triangle's `face` is the caller's Id; `mesh.body` =
  the caller's body. General road: `mesh.body` = the body it meshed (Ids already the body's).
- `FaceSize { face: Ref, h }` (was `name: Name`): resolved by `Brep::resolve_face` on the tag body (swept graded: then
  mapped to the replay face by (Name, surface) for size.rs's internal use; general graded: surface.rs:296 by slot).
  `Refusal::NoSuchFace { face: Ref, why: NameRefusal }` (NoSuch / SourceGone / WrongKind) and NEW
  `Refusal::AmbiguousFace { face: Ref, count: u32 }`. `Refusal` and `FaceSize` lose `Copy` (keep Clone).
- New: `VolMesh::face(&self, r: &Ref) -> Result<u32, NameRefusal>` (= `self.body.resolve_face(r)`, the slot),
  `VolMesh::face_ref(&self, id: Id) -> Result<Ref, NameRefusal>` (= `body.face_ref` of that Id's slot),
  re-export `brep_core::{Ref, NameRefusal, RefKind}`.

fea_core:
- `Support::{Fixed, Roller, Cylinder, Moved, CylinderMoved} { face: Ref, .. }` and `Load::{Force, Pressure, Bearing,
  Remote, Moment} { face: Ref, .. }`; both lose `Copy`; `face()` returns `Option<&Ref>`.
- `Active.faces: Vec<(u32 /*body face slot*/, nodes)>` from `BoundaryTri.face` through one Id -> slot map; `frames`
  resolves each support / load `Ref` ONCE with `mesh.face(r)`: `NoSuchFace { face: Ref, item, index, why: NameRefusal }`
  or NEW `AmbiguousFace { face: Ref, item, index, count }`; a resolved face with no triangle `NoSuchFace` why `NoSuch`.
  `LoadOnSupport` compares resolved SLOTS (two words naming one face now caught). `tris_named` -> `tris_of(slot)`.
- `RollerEdge { roller: Ref (the support's), free: Id }`, `MeshTooCoarse { face: Id, .. }` (was `name`): reports name a
  face by its body Id; `VolMesh::face_ref` spells it. `richardson` ties compare face Ids and refuses
  `NotSameStudy { "body" }` when the two meshes' bodies differ. `cylinder(mesh, &Ref, tol)`,
  `bearing_pressure(mesh, &Ref, total, tol)`. FeaError variants carrying `name: Name` carry `face: Ref`; Display spells
  `Ref::to_word`. `name_words` deleted.
- Existing tests migrated mechanically: `bench::name_where` returns the face's `Ref` (`mesh.face_ref` of the one face
  whose triangles satisfy the predicate); `face_nodes` / `face_mean` take `&Ref`; `general_bracket.rs` / 
  `general_kirsch.rs` drop the `tagged` rename (durable names make it unnecessary); `cylinder_fit.rs` and `refuse.rs`
  rewrite the triangle's `face` Id instead of its name. No test name changes; no tolerance changes.

## 3. The study in the document (part 2, D4; SR1365 statements + replay, SR1366 solve)

Grammar (header unchanged, version 1; keys in writer order; `[..]` optional; every f64 slot takes `(<expr>)` through
the existing `Stmt::Driven` road; every integer slot through THE `int`; a face word through the one word reader):

| statement | keys |
|---|---|
| `material <id>` | `of=<body> lib=<material_core library id>` (one per body; `of=` checked by the reader's `body` road, lex.rs:389) |
| `study <id>` | `of=<body> h=<mm> elements=<max elements> budget=<bytes> [quarter=<n>]` (`quarter` = volmesh `SizeField.per_quarter_turn`) |
| `support <id>` | `study=<id> kind=fixed face=<word>` / `kind=roller face=` / `kind=cylinder face= radial=yes\|no axial=yes\|no tangential=yes\|no` / `kind=moved face= by=[x y z]` / `kind=cylinder-moved face= radial= tangential= by=[..]` / `kind=point at=[x y z] axes=[x y z ⊆]` / `kind=point-moved at= axes= by=` |
| `load <id>` | `study=<id>` then exactly one of `face= force=[x y z]` / `face= pressure=<MPa>` / `face= bearing=[x y z]` / `face= remote=[x y z] at=[x y z]` / `face= moment=[x y z]` / `gravity=[x y z]` |

One face per statement (a person holds three faces with three statements). `face=` is one brep_core word: the index
form `[extrude cap_end 0 0]` (a cap has no source: its Name IS its source) or a source word `[swept extrude l2]`,
`[operand 1 [swept extrude c1]]`, `[operand 1 [instance 3 [swept extrude c1]]]`; stored as canonical text (never
numbers), read by `edge_words`'s per-word body factored into `ref_word` (ONE reader for edges and faces).

Worked document (the SR1333 cantilever, a param driving the length and the load):

```
vug-doc version=1 lin=0.000001 ang=0.000000001
param len value=100
param p value=100
sketch s o=[0 0 0] z=[0 0 1] x=[1 0 0]
point a sketch=s at=[0 0]
point b sketch=s at=[10 0]
point c sketch=s at=[10 10]
point d sketch=s at=[0 10]
line l0 sketch=s a=a b=b
line l1 sketch=s a=b b=c
line l2 sketch=s a=c b=d
line l3 sketch=s a=d b=a
extrude bar sketch=s outer=l0 dir=[0 0 1] length=(len)
material m1 of=bar lib=steel-s235
study t1 of=bar h=(10/3) elements=2000000 budget=4000000000
support root study=t1 kind=fixed face=[extrude cap_start 0 0]
load tip study=t1 face=[extrude cap_end 0 0] force=[0 (-p) 0]
```

Replay (new step after the features, on each body's FINAL solid, `Replay::bodies`): a study whose body is held fails
`Upstream(<held statement>)`; its material resolves in `material_core::Library::builtin()`; each support / load whose
study failed is `Upstream(<study id>)`; its word is read with the document ids declared before it and resolved by
`Brep::resolve_face` on the body; a refusal is a `Failure` at the statement's line (the fix card road below), never a
drop. A study with every statement replayed is a `StudyOut` in `Replay::studies` (owns the body, the restamped sweep
when the body is still its one bare extrude / revolve, the Material, h, elements, budget, quarter, and each
`fea_core::Support` / `Load` with its statement's line and id). `solve_study` meshes (`volmesh_core::mesh_body_sized`
with that sweep, else `mesh_general`) and runs `fea_core::run`; volmesh / fea refusals come back as
`StudyFault::{Mesh, Fea} { line, id, .. }` at the statement an indexed FeaError names (else the study's line). Results
are derived, never written. A param change re-runs through the existing `replay_with`. The writer: fixed key order,
`write(read(t))` byte-identical for canonical text, and adding a study leaves every other written line byte-identical
(asserted). `diff` names a changed load value by field (the writer road, nothing new).

Refusal and fix-card table:

| what | where | name |
|---|---|---|
| unknown verb in an older build | read | `What::UnknownVerb` |
| `of=` not an earlier body / consumed | read | `UnknownRef` / `WrongTarget` / `Consumed` (existing `body` road) |
| second `material` for a body | read | NEW `What::SecondMaterial { body }` |
| study on a body with no earlier `material` | read | NEW `What::NoMaterial { body }` |
| `study=` not a study | read | `WrongTarget` |
| unknown `kind=`, a bad axis word, a `yes\|no` slot | read | `BadValue { key }` |
| a face key on a point kind / missing on a face kind | read | `UnknownKey("face")` / `MissingKey("face")` |
| a load with zero or two of force / pressure / bearing / remote / moment / gravity | read | NEW `What::LoadKind` |
| a face word that does not read | read | `BadValue { key: "face" }` / `BadNumber` / `WrongTarget(id)` (the edge reader's mapping) |
| unknown library id | replay | `Fault::Material(MaterialError::UnknownMaterial)` at the material's line |
| face word naming no face | replay | NEW `Fault::NoSuchFace { name, faces }` (candidates = the body's minted face words) |
| face word naming two or more faces | replay | NEW `Fault::AmbiguousFace { name, faces, count }` |
| a source the word names is on no face (a later edit removed it; the entity deleted; a pattern count dropped) | replay | `Fault::SourceGone { name, source, entity }` (existing variant, existing fix-card road) |
| a word naming an edge or vertex | replay | `Fault::WrongKind` (existing) |
| Doc built in code holding an unreadable word | replay | NEW `Fault::BadFaceWord { name, what }` |
| mesh refusal / fea refusal | solve | `StudyFault::Mesh { line, id, refusal }` / `StudyFault::Fea { line, id, error }` (e.g. `TooLarge` at the study's line) |

What a model edit does to a study's faces (each a test in tests/study.rs):

| edit | effect on `face=` | test asserts |
|---|---|---|
| boolean keeps the face whole | `[operand k ..]` resolves; the index form of a cutter face, which collides with operand 0's, is `AmbiguousFace` count 2 | the source word solves; the index word refuses with its count |
| boolean splits the face (a slot across it) | both pieces carry one source: `AmbiguousFace` count 2 (VUG-BREP-NAMES-SPLIT owed) | Failure at the support's line, count 2 |
| boolean / later cut removes the face | `SourceGone` naming the source and entity | Failure at the line; `Replay::studies` lacks the study |
| sketch entity deleted | word reads the id as gone -> `SourceGone` naming the id as written | same |
| pattern count changed | `[operand 1 [instance k ..]]` survives a count change while k < count; below it `SourceGone` naming the instance | both |
| coincident-face merge (SR1337 / SR1348 6c) | the lift rule: a word naming either part resolves to the merged face; a support on one part and a load on the other refuse `LoadOnSupport` (one face) | resolve + the refusal |
| edge merge (SR1348) | no face changes; every face word resolves as before | the flush join's faces resolve and the study solves |
| a param changes a dimension | replay_with re-resolves; the study follows | proof row P6 |

## 4. The proof table (SR1366; tests/study_bench.rs; each row a document -> replay -> StudyOut -> solve)

Every row ALSO asserts the road adds nothing: the doc-road result is bit-identical to a direct `fea_core::run` on the
SAME mesh with the same faces chosen geometrically (`bench`-style predicate -> `mesh.face_ref`). Material steel-s235
(E 210 GPa, nu 0.3, recalled): every closed form is evaluated with it.

| row | benchmark (SR) | road | reference (source in the test comment) | tolerance carried over |
|---|---|---|---|---|
| P1 | cantilever, fixed root, tip `force=` (SR1333) | swept | Timoshenko P L^3/(3EI) + P L/(kGA), k 5/6 (Timoshenko & Gere); mid-span sigma_zz = 30 MPa | T10 h = 10/3: tip within 1 % (SR1333 measured 0.882 %), sigma_zz within 2 % (0.113 %) |
| P2 | thick cylinder, rollers on three planes, `pressure=` (SR1333) | swept | Lame (hoop at r_i, r_o; u at r_i, r_o) | 1 % (SR1333 level h 2.5: 0.44 % worst) |
| P3 | prescribed bar, `kind=moved` (SR1349) | swept | uniform: reaction = E delta A / L, energy = E A delta^2 / (2 L) | 1e-9 (PIN_UNIFORM) |
| P4 | cantilever under `remote= at=` and `moment=` (SR1349) | swept | beam theory, the SR1333 band per level | remote.rs's band |
| P5 | two pins, `kind=cylinder`, `quarter=4` (SR1349) | swept graded | statics: each pin's reaction = radial + axial split to 1e-12 P, the shear formula to 1e-6 | as two_pins.rs |
| P6 | P3 with `length=(len)`: len 100 -> 60 by `replay_with` | swept | the same closed form at L 60 | 1e-9 |
| P7 | uniaxial bar made by a CUT (120 long box minus 20), rollers on three planes, `force=` on the cut face `[operand 1 ..]` | general | u = F L / (E A), sigma = F / A, exact for T10 | measured, pinned (target 1e-9) |
| P8 | `budget=` too small | — | `StudyFault::Fea { TooLarge }` at the study's line | exact |

Go-red by mutation, one per new test table, logged as .txt, files restored byte-identical by sha256: (1) volmesh
tests/durable.rs: tag against the replay instead of the caller's body; (2) fea tests/durable_names.rs: resolve by first
match instead of `resolve_face`; (3) doc tests/study.rs: drop the AmbiguousFace mapping (fall to NoSuchFace); (4) doc
tests/study_bench.rs: swap the support and load faces.

New tests by name: volmesh_core tests/durable.rs (every road tags against the caller's body, FaceSize by Ref, refusals
by name), fea_core tests/durable_names.rs (swept / graded / general selection by Ref; NoSuchFace with why;
AmbiguousFace with count on an old index word after a union; LoadOnSupport by face identity), doc_core tests/study.rs
(grammar round trip, byte identity, every read refusal, every replay fault, the edit table above, diff),
doc_core tests/study_bench.rs (P1-P8).

## 5. Commits (one ledger id each, row at the END of docs/dev/LEDGER.md, evidence under docs/dev/evidence/wave36-seat/vugstudy/)

1. SR1364 `cad: VUGSTUDYNAMES — select study faces by brep_core's durable Ref on every mesher road` (volmesh_core,
   fea_core, their tests; README rows; vug.md line 7 clause).
2. SR1365 `cad: VUGSTUDYDOC — hold the study in the document (material, study, support, load) and replay it to a typed StudyOut`
   (doc_core Cargo.toml deps, lib.rs, lex.rs, write.rs, diff.rs if its match needs arms, replay.rs; tests/study.rs;
   README row; vug.md line 40 clause).
3. SR1366 `cad: VUGSTUDYSOLVE — solve a document's study and re-run the closed-form benchmarks through the document`
   (doc_core replay.rs / lib.rs `solve_study`; tests/study_bench.rs; the full suites of volmesh_core, fea_core,
   doc_core ONCE; `cargo test --no-run -p vugface_core`; no_std checks).
Each: `./arroyo gates` (deps is the known red), ledger-check RED count before / after, `MEASURE: PASS` in the body.

## 6. NOT built

The face (F4); `expect` statements; build orientation and printed process / infill through the document; T4 through
the document; the two-mesh Richardson estimate through the document; a person's own material library (file-backed);
a statement naming several faces; a boolean body inheriting its operands' material; split-face disambiguation
(VUG-BREP-NAMES-SPLIT); vertex-ring lift; running a solve inside `replay` (replay resolves, `solve_study` solves);
any change to brep_core, vugface_core, vug-view, user-vug or the kernel.

## The seat's verdict

MEASURE: PASS — one name type (brep_core's Ref) resolved by the one resolver on the body the mesh carries, and the study held and replayed by the document with refusals on the fix-card road, is the shape that makes a model and its test one document; re-running the closed-form benchmarks through the document, bit-identical to the direct run, is the right proof.
Conditions (the seat, verbatim in substance): 1 ledger ids SR1364 / SR1370 / SR1371; 2 elements= and budget= OPTIONAL caps, the machine's limits from the caller (solve_study(&StudyOut, Limits { elements, bytes }, Tol), effective = the smaller), TooLarge names which limit and the figure needed, the worked document drops both keys; 3 h= required, STUDY-AUTO-H owed; 4 doc_core's dependency count and a fresh build time before and after, vugface_core and vug-view still compile unchanged; 5 VolMesh.body's heap on the largest fixture and how the byte budget counts it, moved pins said before committing; 6 NoMaterial names the body and the operand materials that exist; 7 every new refusal's Display a person's sentence naming the statement id and the face word as written, pinned; 8 no test name or tolerance change in the migrated tests, before / after name lists and the numeric-literal diff in the evidence; 9 R143.
