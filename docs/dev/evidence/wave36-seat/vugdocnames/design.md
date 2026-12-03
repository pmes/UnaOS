# VUGDOCNAMES (SR1339) — the design document uses the persistent names (plan arc D2 names half, RD-2)

## ALIGN
(a) CODEX §2 handler: **Vug** (3D, "CAD viewing, editing, and CAM/Slicing"; `docs/CODEX.md:45`). What this arc is FOR: a
fillet / chamfer in the design document stays on the edge the person picked when the design upstream is edited (a sketch
line inserted, a parameter changed), and refuses BY NAME when that edge's source is gone; it never re-points silently.
(b) BP-shape-2 / BP-handlers-4 / R104: ONE `no_std` + alloc core, `unaos/libs/cad/doc_core` (`#![no_std]`,
`#![forbid(unsafe_code)]`, lib.rs:55-56), on brep_core's pub API at f3bf6382e only (names.rs: `Ref`, `Ref::from_word_with`
/ `to_word_with`, `Brep::resolve_edge` / `edge_ref`, `NameRefusal`, `OP_WORDS`, `ROLE_WORDS`, `Name::to_word`). Callers:
`vessels/vug-view` and `unaos/crates/user-vug`, both through `vugface_core` (F1 built; F2 links it). NO line lands outside
the core: no face file, no new crate, no dependency, Cargo.toml / Cargo.lock unchanged. What each face will call (the
face arc's job, handed back, not built here; both faces call the same fns and show the same thing):
- the edge tool (vugface_core fillet.rs `record`, which copies `ed.name` today, fillet.rs:266): `brep.edge_ref(slot)` on the
  replayed body, then `doc_core::edge_word(&doc, &r)`, then records `Stmt::Referenced { edit, edges: vec![word] }`;
  shows nothing new (the row text is the writer's line).
- the journal's save (vugface_core journal.rs:729 `saved = write(..)`): `doc_core::write(&doc_core::upgrade(&doc, doc.tol))`;
  shows the upgraded line.
- the journal's fault card: the new `Fault::SourceGone { entity, .. }` ("the sketch line `l3` this fillet's edge came
  from was deleted"), `WrongKind`, `NotManifold`, `BadEdgeWord` by line; `NoSuchEdge` / `AmbiguousEdge` keep their fix
  road (journal.rs:1191 replaces `[name]` with `[candidate]`): for a source word the `name` and the candidates are source
  words without their outer brackets, so that road works unchanged on both forms.
- the tree's value edit (journal.rs:218 / :239 match `Stmt::Fillet { r, .. }` by variant): sees through `Referenced`
  (owed, exactly the SR1334 `Driven` precedent: until then a source-form fillet row is replayed and drawn but its value
  is not editable in the face; the face's own records stay index form until its edge tool calls `edge_ref`).
(c) Rows kept, each checked against this diff: BP-shape-2 (one core, both faces link it; checked: only doc_core/src
changes), BP-handlers-4 (core in unaos/libs, host handler and ring-3 app link the same crate; checked: no face code),
BP-vug-1 (no geometry type added; f64 only; checked: no f32), BP-vug-2 (resolution compares sources by equality, no
epsilon of its own; replay / upgrade take the document's `Tol` as an argument; checked: no literal epsilon added),
BP-vug-3 (the Make untouched; checked: no make_core / Op change), BP-vug-4 (pure: no I/O, no clock; the older-build
witness is a scratch program, not in the crate; checked by `cargo check -p doc_core --no-default-features` with a
go-red), BP-vug-6 (the native document stays a text form a diff can read: the source words are text and diff names a
reference change; checked by tests), BP-vug-7 (intent / apply / verify unchanged in behaviour; checked by the intent
suites and one new test). BP-vug-5 not touched. No blueprint invariant is NEW: the clause on the VUG-DOC §5 row records
the document rule (a source word's entity is a source, not a dependency) as a BUILT clause; no BP row changes.
(d) LAWS: §3 (one arc, the blueprint as the front gate, commit only on the executor branch, no history rewrite, never
stash), §4 (an executor builds and proves its own fixture, runs no battery), §5 (verification from execution, go-red by
mutation, a pipe never scores a verdict, a count names its sha), §8 R131 (this design before the cut), R104 (one core,
both faces), HEAD rules 18-21.

## 1. Measured at f3bf6382e (this worktree, clean)
Suites: `cargo test --offline --locked --no-fail-fast -p doc_core -p sketch_core -p brep_core -p make_core -p geom_core
-p mesh_core -p vugface_core -p vug-view -p photo -p scan -p doc_host` rc 0, **503 passed / 0 failed / 0 ignored**
(names: logs/base-names.txt); `-p doc_core` alone **105 / 0**.
Where the document names a brep entity, from the lexer (content search of lex.rs for `brep_core::` / `Name`): ONLY
`edges=` on `fillet` / `chamfer` (lex.rs:837-850 -> `edge_names` lex.rs:1142, its one caller). `on=` names a statement
id; Op geometry is coordinates; nothing else.
The four-word tables: `OP_KINDS` lib.rs:512, `ROLES` lib.rs:520, `name_words` lib.rs:544; users lex.rs:20 /
:1154-1155, write.rs:615, replay.rs:475 / :479 / :572. brep_core's copies `OP_WORDS` / `ROLE_WORDS` (names.rs:30 / :40)
are pinned byte-identical to them by brep_core tests/names.rs:460-463.
Replay's resolution today: `edit_step` replay.rs:459-497, `src.edges_named(n)` -> 1 / 0 (`NoSuchEdge`) / many
(`AmbiguousEdge`), candidates `unique_edges` replay.rs:571.
Sketch entity ids: replay mints sketch-LOCAL `EntityId`s (`Sketch::new()` per sketch, replay.rs:281; `add_point` etc.),
so two sketches both hold `EntityId(0)`: a body made from two sketches (every through hole, SR1332's fixtures) carries
`Source::Swept { entity: EntityId(k) }` from both, and an `EntityId -> text` closure for `to_word_with` is NOT a function
there (it cannot spell `[operand 0 [swept extrude l1]]` and `[operand 1 [swept extrude c1]]` when l1 and c1 are both
local id 4).
Face constraints (read only, files this arc may not touch): `Stmt::Fillet { id, on, edges: Vec<Name>, r }` is built by
struct literal in vugface_core fillet.rs:268-269 and vug-view tests deviation.rs:408, journal.rs:884 / :943, and
destructured exhaustively (no `..`) in vug-view tests/fillet.rs:212; `Fault::NoSuchEdge { name, edges } |
Fault::AmbiguousEdge { name, edges }` is destructured exhaustively in vugface_core journal.rs:1191. So neither the
`edges` field's type nor `AmbiguousEdge`'s field set can change without editing those files.
Older build, RUN (scratch program on `git archive f3bf6382e unaos/libs`, logs/older-reader.txt): the f3bf6382e reader on
five documents: `edges=[[edge [swept extrude l1] [swept extrude l2]]]` -> `Refusal { line: 12, col: 24, BadValue
{ key: "edges" } }` (col 24 = the new word's `[`); a chamfer source word -> line 12 col 25 BadValue; a mixed
`[[extrude sweep 0 1] [edge ...]]` -> line 12 col 44 (the second word) BadValue; an end-ring `[edge [operand 0 ..] ..
[vertex ..] [vertex ..]]` -> col 24 BadValue; the old-form control reads (11 statements). It REFUSES, never misreads
(every new word's head is edge / vertex / swept / operand / blend / corner, never an op word, so its four-word check
cannot accept one): **version 1 kept** (SR652 / SR1332 / SR1334 precedent).
brep_core support on the cut plate (40 x 30 x 10, r 5 through hole, logs/rim-base.txt): fillet r 1 of the hole's top rim
-> volume 11207.558735513932 (removed 7.0431 = Pappus 2 pi (R + r (10 - 3 pi)/(12 - 3 pi)) (1 - pi/4) r^2); chamfer 1 x 1
of the rim -> 11197.8466757834 (removed 16.755 = 2 pi (R + r/3) r^2 / 2); the plate corner (0,0) fillet r 1 -> removed
10 (1 - pi/4), chamfer 1 x 1 -> removed 5. All supported today, so every closed form below is reachable.
Base geometry dump for the regression check (logs/dump-base.txt): 20 fixture literals that read, 12 solids; per solid
every vertex's coordinates as f64 bits and Name, every edge's Name and curve, every face's Name and surface, the volume's
bits, failures, body table.

## 2. The mechanism extended (by name) and what is NOT duplicated
- Parsing / spelling a word: brep_core `Ref::from_word_with` / `Ref::to_word_with` (THE grammar; doc_core keeps no copy).
  The four-word index form is brep_core `Ref::Name` + `Name::to_word`; `OP_KINDS` / `ROLES` / `name_words` are DELETED and
  every user moves to `brep_core::OP_WORDS` / `ROLE_WORDS` / `Name::to_word` (one table).
- Resolution: brep_core `Brep::resolve_edge` for both forms (`Ref::Name` is today's `edges_named` exact rule by
  brep_core's own code, names.rs:727, so an old word resolves exactly as before). Minting: `Brep::edge_ref`.
- The wrapper shape: SR1332 `Stmt::Combined` / SR1334 `Stmt::Driven` (a new form wraps the unchanged statement, so the
  face's struct literals compile and an older face never reads it as a literal it could save over).
- Diff: its ONE generic field road (diff.rs `fields` / `same_value`) unchanged; the only addition is that an `edges`
  field compares on the UPGRADED form (below) — the upgrade road is the one mechanism, not a second comparator.
- Not duplicated: no word grammar, no resolution rule, no edge-key computation, no second name table in doc_core.

## 3. The design
### 3.1 Document-scoped entity ids (replay.rs)
The id <-> EntityId map is the statement index: the entity declared by statement `i` (a point / line / circle / arc,
through `Stmt::plain`) is `EntityId(i)`. In `sweep` (replay.rs:604), after the profile is found (still by its
sketch-local ids, unchanged), each profile edge's `src` is restamped local -> text (`Work::name_of`) -> `EntityId(i)`
before `extrude` / `revolve`. Then every `Source::Swept` in every body of one replay names a document statement, so the
map is one-to-one and `to_word_with` / `from_word_with` take one closure each. Effect on bodies: geometry, every Name,
every Id, the solid order and the body table are unchanged (checked bit for bit against logs/dump-base.txt, §5 T4); only
the entity NUMBER inside `Face::src` changes (sketch-local -> statement index). Nothing outside brep_core reads
`Face::src` (content search of vugface_core, vug-view, tools, step_core, make_core, doc_core at the cut: no hit).
### 3.2 The statement (lib.rs)
- `Stmt::Fillet` / `Stmt::Chamfer` UNCHANGED (`edges: Vec<brep_core::Name>`): the index form. A document whose every edge
  word is a four-word index word reads to exactly today's `Doc` (every fixture, every face record).
- NEW `Stmt::Referenced { edit: Box<Stmt>, edges: Vec<String> }`: a fillet / chamfer with at least one SOURCE word. `edit`
  is the `Fillet` / `Chamfer` with `edges` empty (its id, on, r / d1 d2); `edges` the words in order, each the CANONICAL
  bracketed word (`Ref::to_word_with` over the document's ids; an index word inside a mixed statement is its
  `[op role a b]`). The words are stored as TEXT, never as `Ref` values with numeric EntityIds: an applied proposal or a
  hand edit that inserts a statement earlier shifts statement indices, and a stored number would then name another
  entity silently; the text names the id the person wrote and is re-parsed against the current document at replay.
  A `Driven` wraps a `Referenced` (the `r=(expr)` case) the way it wraps a `Combined`. `id()` / `refs()` delegate to
  `edit`; `refs()` does NOT add a source word's entities (a source is not a dependency: see 3.3).
- `pub fn edge_word(doc: &Doc, r: &brep_core::Ref) -> Option<String>`: the canonical word of a reference minted on a body
  this document replayed (`EntityId(i)` -> the id of statement i); `None` when an entity names no entity statement.
- `pub fn upgrade(doc: &Doc, tol: Tol) -> Doc` (3.5).
- Deleted: `OP_KINDS`, `ROLES`, `name_words`.
### 3.3 The reader (lex.rs)
`edges=` keeps its shape: a non-empty list of lists (`BadValue { key: "edges" }` at the value otherwise, as today). Each
word is rendered from the lexed tree back to text with a byte-offset -> column map and read by `Ref::from_word_with`; the
closure maps an id word: an entity declared on an earlier line -> `EntityId(its statement index)`; an id declared earlier
but not an entity -> refused `WrongTarget(id)` at the word's column; an id NOT declared on an earlier line -> accepted as a
SOURCE THAT IS GONE (a placeholder EntityId above every statement index, spelled back as the same text). Why soft: an
edge word's entity is what a derived edge was made FROM, not something the statement needs to be read; its absence is a
state of the design that replay reports at the statement's line (`SourceGone` naming the id), exactly as today's index
word naming a vanished edge is replay's `NoSuchEdge`, never a read refusal; and the face's row delete (vugface_core
journal: a reread refusing `UnknownRef` blocks the delete) then lets a person delete the sketch line and see the fillet
say so. WordRefusal mapping: `bad number` -> `BadNumber`, `unknown entity` -> `WrongTarget(id)`, every other ->
`BadValue { key: "edges" }`, each at the offending token's column; an `(expr)` inside a word -> `BadNumber` at its `(`
(today's refusal, param.rs:250); a string -> `BadValue`. These equal today's column for every index-form refusal (the
existing pins at doc.rs:532-536, param.rs:250 stay green). All words index form -> `Stmt::Fillet` / `Chamfer` (today's
Doc); any source word -> `Stmt::Referenced` with every word canonical.
### 3.4 The writer (write.rs)
`Stmt::Referenced`: the edit's own line with `edges=[<word> <word> ...]` (the stored canonical words), its values
through THE number writer (so a `Driven` slot still writes its expression). `Stmt::Fillet` / `Chamfer` unchanged (via
`Name::to_word`). Byte determinism: same Doc -> same bytes; `write(read(t)) == t` for canonical text of both forms;
`read(write(d)) == d` for both.
### 3.5 Replay and upgrade (replay.rs)
`edit_step` resolves each word (index: `Ref::Name(n)`; source: the stored word through `Ref::from_word_with` with the map
restricted to entity statements BEFORE this statement, a later or undeclared id a gone placeholder) by
`src.resolve_edge`, then brep_core `fillet` / `chamfer` on the resolved Ids exactly as today. NameRefusal -> Fault, at the
statement's line, with `name` = the word without its outer brackets (index form: today's four words):
- `NoSuch` -> the existing `NoSuchEdge { name, edges }`;
- `Ambiguous { count }` -> the existing `AmbiguousEdge` carrying the count: **GRANT ASKED (G1)**: add `count: u32` to
  `AmbiguousEdge`; that breaks exactly one pattern, vugface_core/src/journal.rs:1191 `Fault::NoSuchEdge { name, edges } |
  Fault::AmbiguousEdge { name, edges }`, whose fix is the one-token edit `Fault::AmbiguousEdge { name, edges, .. }` on that
  line (no behaviour change). WITHOUT the grant: `AmbiguousEdge { name, edges }` keeps its shape and the count is carried
  by a NEW variant `Fault::AmbiguousRef { name, count, edges }` for the source form only, the index form keeping today's
  `AmbiguousEdge` with no count. The seat chooses in its verdict; I build G1 if granted.
- `SourceGone { src }` -> NEW `Fault::SourceGone { name, source, entity: Option<String> }`: `source` the gone source's
  word (spelled with the document's ids, outer brackets off, e.g. `swept extrude l3`), `entity` the id of the innermost
  swept entity it names (`l3`), the face's sentence "the sketch line `l3` this fillet's edge came from was deleted".
- `WrongKind { want, got }` -> NEW `Fault::WrongKind { name, want: brep_core::RefKind, got: brep_core::RefKind }` (a face
  or vertex word in `edges=`).
- `NotManifold { vertex }` -> NEW `Fault::NotManifold { name, vertex: brep_core::Id }`.
- a stored word that does not parse (only a Doc built in code can hold one) -> NEW `Fault::BadEdgeWord { name, what }`.
Candidates (`edges` of NoSuchEdge / AmbiguousEdge): index form -> today's `unique_edges` four-word list (unchanged);
source form -> the minted word of every edge of the `on` solid whose `edge_ref` mints, outer brackets off.
`Debug` keeps the pre-SR590 one-word style (`SourceGone("swept extrude l3")` etc.); intent's `fault_name` gains the new
words (its match is exhaustive).
`upgrade(doc, tol)`: replays `doc` once; for each fillet / chamfer statement (bare, `Referenced`, or under `Driven`) whose
`on` solid replayed, each INDEX word that resolves to one edge and whose `edge_ref` mints and whose minted word names
only entities declared before the statement is replaced by the minted word; the statement becomes `Referenced` when any
word is source form. WHEN IT CANNOT, the old word is written UNCHANGED: the `on` solid did not replay (Upstream), the
word does not resolve today (NoSuch / Ambiguous: it keeps faulting by today's rule), `edge_ref` refuses (two edges with
the same face pair and the same end rings: Ambiguous; NotManifold), or the minted word would name an entity declared
after the statement. A statement nothing upgrades is returned unchanged (so a document with nothing to upgrade
round-trips byte-identical). `read`, `replay`, `replay_with`, `write` change nothing: an old document that is only read
and replayed (and written) is byte-identical; only an explicit `upgrade` rewrites, and the face's save calls it (owed to
the face arc: see ALIGN (b)). "Upgraded on the next write" is therefore: the next write of `upgrade(doc)`; `write` itself
stays a pure Doc -> text function (it cannot replay, and making it replay would break every existing `write(read(t)) ==
t` pin on index-form fixtures).
### 3.6 Diff (diff.rs)
Choice: CANONICAL FORM = THE UPGRADED FORM. When a statement's `edges` field differs as text between the two documents,
diff upgrades each document once (lazily, at most one replay per side per diff call) and compares that statement's
`edges` text in the two upgraded documents by the same `same_value`; equal -> no Field (an upgrade-only rewrite, old word
-> new word for the same edge, is not a design change); different -> the field is reported with the ORIGINAL texts (`~
fillet f1 edges: [[old]] -> [[new]]`), the way every other change is named. Justified: the identity of an edge is only
decidable on the replayed body (an index word and a source word share no text); the upgraded word is that identity
written down, and it is the same road the save takes, so diff and save cannot disagree. `ordered` sees `Referenced` as a
fillet / chamfer (a moved edit stays a Moved).
### 3.7 intent / suggest / from_sketch
No site builds or matches a `Name` or a fillet statement (content search: intent.rs, suggest.rs, from_sketch.rs have no
`Name`, `Fillet`, `Chamfer`, `edges_named`); `fault_name` gains the new Fault words. One new test: `intent::apply` of a
constraint proposal inserted BEFORE the sketch's lines (shifting every statement index) keeps a source-form fillet
resolved (the text storage choice of 3.2, exercised).

## 4. Files and the shape of each change
- unaos/libs/cad/doc_core/src/lib.rs: `Stmt::Referenced`; `id` / `refs` arms; delete OP_KINDS / ROLES / name_words;
  re-export `edge_word`, `upgrade`; module doc line.
- src/lex.rs: `edge_words` replaces `edge_names` (render + from_word_with + the closure + the refusal map); State keeps
  each entity id's statement index; the fillet / chamfer arm builds Fillet / Chamfer or Referenced.
- src/write.rs: `Referenced` arm; `write_edit` through `Name::to_word`.
- src/replay.rs: the statement-index map; profile restamp in `sweep`; `edit_step` on words through `resolve_edge`; the
  NameRefusal -> Fault map; new Fault variants (+ G1 count); candidates per form; `Debug`; `upgrade`; `edge_word`.
- src/diff.rs: the upgraded-form comparison of `edges`; `ordered` sees `Referenced`.
- src/intent.rs: `fault_name` arms.
- tests/bool.rs: the ONE flip (`a_fillet_on_a_cut_body_meets_ambiguous_edge_until_names_carry_their_source` -> renamed
  `a_fillet_on_a_cut_body_resolves_by_its_source_to_the_closed_form`, before / after quoted in the commit body).
- tests/names.rs (new), README (doc_core row), docs/dev/LEDGER.md (SR1339 at the end), docs/dev/blueprint/vug.md (two exact-
  substring edits: the VUG-BREP-2 row's `VUG-BREP-NAMES (carried: sketch EntityId into `Name`, and Id persistence across
  two operands)` retired to `VUG-BREP-NAMES BUILT by SR1331 (the VUG-BREP-1 row; the document reads and writes it, VUG-DOC-
  NAMES BUILT by SR1339 in the VUG-DOC row)`; the VUG-DOC row gains the clause `VUG-DOC-NAMES BUILT by SR1339 (...)`; the VUG-BREP-1
  row is not edited (the brief names the VUG-BREP-2 mention and the document row only; its `owed VUG-DOC-NAMES` pointer
  is answered by the VUG-DOC row's BUILT clause)),
  docs/dev/evidence/wave36-seat/vugdocnames/.
- NOT touched: brep_core, sketch_core, geom_core, make_core, vugface_core, vug-view, user-vug, tools, kernel, Cargo files,
  docs/dev/exec-branches.txt (unless G1 is granted: then the one token in vugface_core journal.rs:1191 and nothing else).

## 5. Tests (tests/names.rs; closed forms in comments; tolerance measured on the first run, then pinned)
T1 THE ONE THAT MATTERS: plate `param w value=40`, h 30, t 10, points at `(w)`, fillet r 2 on the vertical edge at the
corner (w, 0) named `[edge [swept extrude l1] [swept extrude l2]]`. Edit A: the corner at (0, 0) cut by a new line l5
(points (0, 5), (5, 0)) inserted before l1 in the text and the loop, so every index shifts (asserted: the index Name of
the filleted edge on the base body lands on another edge of the edited body, the defect); edit B: `replay_with` w = 55.
New form: the fillet's blend lies on the SAME physical edge (the replaced edge's end points (w, 0, 0) / (w, 0, 10) at the
pinned tolerance, read from the edge the source word resolves to before the fillet runs) and volume = (w h - c^2/2) t -
(4 - pi) r^2 t / 4 (c = 5 after edit A, 0 before), pinned rel. Old form, the same document with the index word: shown to
MOVE (its edge's ends are not at (w, 0)) or refuse by name, whichever is measured; the assertion pins which.
T2 SourceGone: line l2 deleted (the loop closed by a new line l9 through the same points): replay `SourceGone` at the
fillet's line, `entity: Some("l2")`, `source: "swept extrude l2"`; the document reads (the delete is not a read refusal).
T3 the cut body (SR1332's through hole): the plate corner fillet r 1 by its source word -> 12000 - 250 pi - 10 (1 - pi/4)
(the flipped test); chamfer 1 x 1 of the same edge -> 12000 - 250 pi - 5; the hole's top rim fillet r 1 -> minus 2 pi (5 +
(10 - 3 pi)/(12 - 3 pi)) (1 - pi/4) and chamfer 1 x 1 -> minus 2 pi (5 + 1/3) / 2, each by its source word (`[edge
[operand 0 [extrude cap_end 0 0]] [operand 1 [swept extrude s2o]]]`), pinned rel.
T4 old form: every existing fixture literal (the 20 that read) replays to geometry bit-identical to f3bf6382e (the same
dump, scratch program, evidence file diff empty); in-test: each index-form fillet fixture `upgrade`s, writes, reads back
and replays to the same solids (vertex bits, Names, volume) as the index form; read + replay + write of an old document is
byte-identical; `upgrade` of a document with nothing to upgrade is equal to it.
T5 split face: the slot through a plate (SR1331's case, as a document: plate minus a box-profile extrude cut through):
an edge word on the split pair `[edge [operand 0 [extrude cap_end 0 0]] [operand 0 [swept extrude l1]]]` -> AmbiguousEdge
at its line with count 2 (G1; else AmbiguousRef).
T6 `replay_with` override of w (and of h) on the T1 document: every reference resolves, volumes to the closed form.
T7 text: round trip of both forms byte-identical; reader refusals by name and column (`WrongTarget` for a sketch id in a
word, `BadValue` for an unknown tag, `BadNumber` for `(0)`); an undeclared id reads; diff: an upgrade-only rewrite is
empty, a reference changed to another edge names `edges`; an older build's witness filed (logs/older-reader.txt).
T8 `WrongKind` (a face word `[swept extrude l1]` in `edges=`), `BadEdgeWord` (a code-built garbage word), intent::apply
index-shift case (3.7). NotManifold: mapped, NOT reachable from a document (every replayed body is a manifold solid);
stated untested.
Go-red by mutation, one per table, logged, file restored byte-identical by sha256: T1 profile restamp off (the source word
loses the entity -> SourceGone / wrong edge), T2 placeholder mapped to a real id, T3 the edit resolution back to
edges_named, T4 restamp changing a Name, T5 count dropped, T7 diff upgraded compare off, T8 WrongKind mapped to NoSuch.
Guards after: the same eleven packages, name sets identical to logs/base-names.txt apart from the added tests and the one
renamed flip; `cargo check -p doc_core --no-default-features` rc 0 with a go-red (std in the core); `./arroyo gates` (25
gates, deps red at the cut); `ledger-check` RED count before and after equal.
