# VUGDOCBOOL (plan arc D1, DOC-BOOL; decision RD-4; LEDGER SR1332) — design

Executor vugdocbool, worktree /home/user/exec/vugdocbool, branch exec-rmbp-vugdocbool, cut 99a98dab6 (measured:
`git log --oneline -1` = 99a98dab6, `git status --short | wc -l` = 0). Every anchor below read at 99a98dab6.

## ALIGN

(a) CODEX handler: **Vug** (docs/CODEX.md §2: 3D, "CAD viewing, editing, and CAM/Slicing"). What this arc is FOR:
the design document can say "this pull cuts / joins / intersects that body" and "body A minus body B", so a design can
hold a hole, a pocket or a boss (plan G1, gap measured: `doc_core::Stmt` has no boolean verb, `lib.rs:196-231`, and
replay pushes every extrude / revolve as its own solid, `replay.rs:311-317`).

(b) BP-shape-2 / BP-handlers-4 / R104: the capability lives in ONE `no_std` + `alloc` core, **`unaos/libs/cad/doc_core`**
(`#![no_std]` `#![forbid(unsafe_code)]`, `lib.rs:44-45`), which already takes brep_core, sketch_core and make_core by
path and geom_core's one `Tol` through sketch_core's re-export (`lib.rs:79`; `sketch_core::Tol` is geom_core's). No new
crate, no new dependency, no private stand-in: the booleans are brep_core's `union` / `difference` / `intersection`
(`brep_core/src/bool.rs:55/60/65`) called as they are; the operation value is brep_core's own `Op`
(`bool.rs:48`, re-exported `lib.rs:52`), never a doc_core copy of it.
The two callers, both through the face core `vugface_core` (RD-1; arcs F1 / F2), and the exact fns each will call:
- host face `vessels/vug-view` (today `journal.rs:146` `regenerate` -> `doc_core::replay`; F1 moves that file into
  vugface_core): `doc_core::read` / `read_with` / `Doc::reread`, `doc_core::write`, `doc_core::replay(&doc, doc.tol)`
  reading the NEW `Replay::bodies: Vec<BodyOut>` (`BodyOut { id, at, brep }`: one entry per live body, in document
  order) as the solids to draw — this REPLACES the face's own copy of the body-slot rule (`journal.rs:566`
  `live_solids`, used at `journal.rs:152`) when F1/F3 swap to it — and `Replay::failures` (`Failure { line, id, fault }`)
  for the tree's refusal text (the Fault Debug words, `deviation.rs:712` `fault_text`), `doc_core::diff(..).text()`
  for the change list. What it shows: each body as one solid (the plate with its hole), a tree row `extrude hole ...
  as=cut into=plate`, a refusal at its line.
- UnaOS face `unaos/crates/user-vug` (F2 links vugface_core, doc_core, brep_core ...; plan 4.2 row F2): the same
  calls, the same `Replay::bodies` drawn, the same failure lines. It shows the identical body.
Lines landing outside the core: NONE in code. This arc adds nothing to a face (it is not a face arc): vug-view and
tools/photo are untouched; the docs lines (README, LEDGER, vug.md clause, evidence) are records.

(c) Rows kept, each checked against the diff:
- BP-shape-2 — kept: the capability is in doc_core only; no host-only or kernel-only code.
- BP-handlers-4 — kept: ONE shared core; the body rule is transcribed INTO the core from the face (`journal.rs:566`),
  read-only there; the face's copy retires when F1/F3 read `Replay::bodies` (named owed, not built here).
- BP-vug-1 — kept: every coordinate stays f64 in brep_core; doc_core adds no geometry arithmetic.
- BP-vug-2 — kept: replay hands the document's `Tol` to brep_core's boolean exactly as it hands it to `extrude`
  (`replay.rs:268` `bt`); the empty / split checks are counts of `Brep::solids`, no epsilon of doc_core's own.
- BP-vug-3 — kept: an Op `on=` a cut feature or a boolean id attaches to the body AFTER the cut (the id joins replay's
  `built` set, `replay.rs:269/334`).
- BP-vug-4 — kept: pure (value in, `Replay` / named refusal out), alloc only, no I/O; `cargo check -p doc_core
  --no-default-features` rc 0 is the proof, with a go-red.
- BP-vug-6 — kept: the document stays text a diff reads; the new keys have one canonical spelling and position and
  `diff` names them through its existing generic road.
- BP-vug-5, BP-vug-7 — untouched (scan_core, intent / suggest code unchanged); measured note below (intent / suggest
  read `Replay::solids`, which keeps its meaning: one solid per statement).
- BP-shape-10 (deps) — kept: no dependency added; Cargo.toml / Cargo.lock unchanged.
No BP id changes and no new BP invariant: the body model is a property of the document format, recorded as a §5 clause
on the VUG-DOC row (the row that names the document), `VUG-DOC-BOOL BUILT by SR1332 (...)`.

(d) LAWS governing the arc: §3 (one arc, the blueprint front gate, commit only on the executor branch, never stash /
rewrite, ledgers), §4 (Opus; the executor builds and proves its own fixture, go-red by mutation; no battery), §5
(verification from execution; a pipe launders the verdict: `cmd > log 2>&1; echo rc=$?`; a count is scoped to its sha;
require a property not a limitation), §8 (R131: this design is the second measure; the MEASURE line rides the commit).

## Measurement of the code at the cut

- `lib.rs:196-231` `enum Stmt`: `Extrude { id, sketch, outer, dir, length }` (:206), `Revolve { id, sketch, outer,
  axis_o, axis_d, angle }` (:208), `Fillet` / `Chamfer { on, edges, .. }` (:220-222), `Photo` (:230, SR652).
  `Stmt::id` (:236), `Stmt::refs` (:256, SR551: the reference graph intent reads). `enum What` (:342-389). Word tables
  `OP_KINDS` / `ROLES` (:429-447), `word_of` / `of_word` (:456-463).
- `lex.rs:540` `statement`: the `"extrude" | "revolve"` arm (:583-600) takes `sketch` / `outer` / `dir` + `length` or
  `axis_o` + `axis_d` + `angle` through `Fields` (`opt` / `req` / `done`, :458-526; `done` refuses the first leftover
  key `UnknownKey` at its column); declares the id `Kind::Feature` (:598). `State` (:295) holds `decls`; `State::target`
  (:314) refuses `UnknownRef` / `WrongTarget` by column. A reference is to an id declared on an EARLIER line (one
  namespace), so "a body defined later" is `UnknownRef` at read.
- SR652 precedent (`lex.rs:747-760`): a new verb (`photo`) with no version bump, "An older build refuses the verb by
  name (`UnknownVerb`)" (`lex.rs:768`); SR660 (`lex.rs:756`): a new OPTIONAL key (`h=`) written only when set
  (`write.rs:333-335`), so documents without it are byte-identical and an older build refuses the key by name
  (`UnknownKey`). `VERSION` stays 1 (`lib.rs:88`).
- `write.rs:176` `stmt`: extrude / revolve writers (:215-229), fixed key order; an Option key omitted when None.
  `stmt_text` (:541) is the per-statement text diff reads.
- `replay.rs:158` `replay`: step 3 (:267-318) builds each extrude / revolve's solid and pushes `SolidOut { id, brep }`;
  `edit_step` (:372) resolves a fillet / chamfer's `on` as the LAST solid with that id (:377) and pushes its own solid;
  dependants fail `Upstream(<id waited on>)`. `enum Fault` (:36-59) with a hand-written `Debug` (:488-505: the words
  vug-view's `fault_text` prints). `struct Replay` (:71-78, `#[derive(Default)]`, built only inside doc_core: content
  search of vessels / tools / libs / unaos for `Replay {` found only vein_core's unrelated fixture).
- `diff.rs:186` `ordered`: the statements whose order replay reads; every field change comes through the ONE generic
  road (`stmt_text` split into key=value, :107-156).
- brep_core (read-only, today's pub API only): `union` / `difference` / `intersection(&Brep, &Brep, Tol) ->
  Result<Brep, Refusal>` (`bool.rs:55-67`); "A union of disjoint solids is two solids of one shell each; an empty result
  is an empty Brep" (`bool.rs:23`; tests bool.rs `disjoint_union_is_two_solids`, `disjoint_intersection_is_empty`);
  `Refusal` (`lib.rs:72`: `NotClosedForm`, `Unsupported(&str)`, `Contact { what, a, b }`, ...); `properties`
  (`mass.rs:183`); `Brep: PartialEq` (`topo.rs:144`). No missing pub fn.
- The face rule to transcribe (`vessels/vug-view/src/journal.rs:566` `live_solids`, applied at `:152`): bodies in
  document order; an extrude / revolve appends its id; a fillet / chamfer REPLACES the slot whose current id equals its
  `on` with its own id ("an edit's solid stands in its on solid's place"); each slot's brep is that id's LAST solid.
- The representation constraint (measured): three struct literals OUTSIDE this arc's files build `Stmt::Extrude` with
  every field — `vessels/vug-view/src/journal.rs:315`, `vessels/vug-view/src/photo.rs:809`,
  `tools/photo/src/main.rs:80` — so a field added to `Extrude` / `Revolve` breaks two crates this arc may not edit
  (journal.rs is mid-move by F1). Every vug-view `match` over `Stmt` carries a `_` arm (`journal.rs:163, 206, 224, 569,
  603, 610, 634, 639`; content-searched), and the one `match` over `Fault` too (`journal.rs:855-888`), so a NEW variant
  compiles in every consumer.

## The mechanism extended, and the shape of each change

### Representation (lib.rs)

- `Stmt::Combined { feature: Box<Stmt>, op: brep_core::Op, into: String }` — an extrude or revolve (the `feature`,
  unchanged, carrying its own id) whose solid combines into the body `into`: `as=join` = `Op::Union`, `as=cut` =
  `Op::Difference`, `as=common` = `Op::Intersection`. `as=new` (the default) IS the bare `Extrude` / `Revolve`, so
  "into= on as=new" is unrepresentable in the type and every existing document reads to the same `Doc`.
  Why a wrapper and not two new fields: (1) the three struct literals above keep compiling, no file outside the grant
  moves; (2) an OLDER face (vug-view before F3) that meets a cut sees an unknown statement in its `_` arms instead of
  matching `Stmt::Extrude` and drawing the CUTTER as new material — a wrong picture; the face arc F3 adds the arm.
- `Stmt::Boolean { id: String, op: brep_core::Op, a: String, b: String }`.
- `Stmt::id`: `Combined` -> `feature.id()`; `Boolean` -> `Some(id)`. `Stmt::refs`: `Combined` -> `feature.refs()` then
  `into`; `Boolean` -> `[a, b]` (the reader's key order).
- Word tables (the ONE spelling each): `COMBINES: [("join", Op::Union), ("cut", Op::Difference), ("common",
  Op::Intersection)]` for `as=` (the word `new` is the bare statement), `BOOL_OPS: [("union", ..), ("difference", ..),
  ("intersection", ..)]` for `op=`.
- `What` gains: `IntoOnNew` (an `into=` on an extrude / revolve with `as=new` or no `as=`), `SameBody(String)` (a
  boolean whose `a` and `b` name one body), `Consumed { body: String, by: String }` (a body an earlier boolean consumed,
  named with that boolean's id).
- Module doc: one bullet for VUGDOCBOOL (SR1332).

### Reader (lex.rs)

- `State` gains `bodies: BTreeMap<String, Option<String>>` (body id -> the boolean that consumed it).
- `"extrude" | "revolve"` arm: after the existing keys, `as=` (optional; `new` | a `COMBINES` word, else
  `BadValue { key: "as" }`) and `into=` (optional). `as=new` / absent with `into=` -> `IntoOnNew` at `into`'s column;
  join / cut / common without `into=` -> `MissingKey("into")`; `into=` checked by a new `State::body` (ref_word ->
  `UnknownRef` when not declared on an earlier line — a later body included — `WrongTarget` when the id is not a body
  (a sketch, an entity, a combining feature, a fillet, an Op), `Consumed { body, by }` when a boolean consumed it). The
  id declares `Kind::Feature` as today (an Op or fillet may stand on it); only `as=new` opens a body. The result is the
  bare statement or `Combined { feature, op, into }`.
- `"boolean"` arm: `need_id`, `op=` by `BOOL_OPS` (`BadValue { key: "op" }`), `a=` / `b=` by `State::body`,
  `a == b` -> `SameBody(a)` at `b`'s column, then the id declares `Kind::Feature`, opens a body, and marks `a` and `b`
  consumed by it.
- An older reader (doc_core at 99a98dab6) on each new spelling, by its code path: `extrude ... as=cut into=plate` and
  `revolve ... as=... into=...` -> `UnknownKey("as")` at the `as` column (`Fields::done`, `lex.rs:520-525`; `as` is the
  first leftover in the canonical order); `boolean b1 op=... a=... b=...` -> `UnknownVerb("boolean")` at column 1
  (`lex.rs:768`). A document without a cut or a boolean writes no new byte and reads in the older build. No version
  bump (the SR652 / SR660 precedent: a new verb and a new optional key, version 1 kept). Witnessed by execution: the
  cut's own doc_core (`git archive 99a98dab6 unaos/libs/cad/doc_core` into scratch, a throwaway scratch crate with path
  deps to this worktree's cores) reads the three new spellings and prints the refusal each gives; the log is evidence,
  not a committed test.

### Writer (write.rs)

- `Combined`: the feature's own line (the existing arm, unchanged bytes), then ` as=<join|cut|common> into=<body>`.
- `Boolean`: `boolean <id> op=<union|difference|intersection> a=<body> b=<body>`.
- Canonical position and spelling: `as=` then `into=`, after `length=` / `angle=`; `as=new` is never written (a hand
  edit that spells it reads to the same Doc; the canonical text omits it). Byte determinism and round trips: `read(write(
  doc)) == doc` and `write(read(text)) == text` for every fixture, tested.

### Replay: the body model (replay.rs)

A body table in step 3, document order, each `Body { id, at, brep: Result<Brep, String> }` (`id` the statement that
opened it, `at` the statement standing in it now, `Err(w)` = held by the failed statement `w`):
- extrude / revolve (bare): unchanged code path and `SolidOut`; on success it opens `Body { id, at: id, Ok }`.
- `Combined { feature, op, into }`: the target body by `into` — absent (its opener failed) -> `Upstream(into)`; held
  `Err(w)` -> `Upstream(w)`. Else the feature's solid is built by the SAME code as a bare extrude / revolve (the existing
  arm, factored into one fn `sweep` so there is one road); its own refusals (`NoProfile`, `Brep(..)`, `Upstream`) name
  this line; then `brep_core::{union, difference, intersection}(&body, &tool, tol)` by `op`: `Err(e)` -> `Brep(e)`
  (brep_core's own name passed through: `NotClosedForm`, `Unsupported(..)`, `Contact { what, .. }`) on this line;
  `Ok(r)` with `r.solids.len() == 0` -> `EmptyBody`; `> 1` -> `MultipleSolids { solids }`; else the body's brep becomes
  `r`, `at` becomes this id, the id joins `built`, `SolidOut { id, brep: r }` is pushed (the statement's solid IS the
  combined body, so a fillet / Op `on=` it stands on the body after the cut). Any failure holds the body `Err(id)`.
- `Boolean { id, op, a, b }`: both bodies live (else `Upstream` of the first absent / held, `a` first); the brep_core
  call and the same three checks; success: `a`'s slot becomes `Body { id, at: id, Ok(r) }`, `b`'s slot leaves the
  table, the id joins `built`, `SolidOut { id, r }` pushed; failure: `a`'s slot becomes `Body { id, at: id, Err(id) }`,
  `b`'s leaves (read guarantees neither is named again).
- fillet / chamfer: `edit_step` unchanged; after it, the face's slot rule transcribed: a body whose `at` equals the
  edit's `on` takes the edit's solid and `at = edit id` on success, or is held `Err(edit id)` on failure. (As in the
  face, an edit on a statement no longer standing in a body changes no body; its `SolidOut` stays in `solids`.)
- `Fault` gains `EmptyBody`, `MultipleSolids { solids: usize }`, `NotSweep` (a `Combined` whose `feature` is not an
  extrude / revolve: only a Doc built in code can hold one; the reader builds no other), with Debug words `EmptyBody`,
  `MultipleSolids(<n>)`, `NotSweep`.
- `pub struct BodyOut { pub id: String, pub at: String, pub brep: Brep }`; `Replay` gains `pub bodies: Vec<BodyOut>`:
  the bodies whose every step regenerated, in table order. A held body is absent; its failing statement is in
  `failures` by line. `Replay::solids` keeps its meaning (one solid per statement that regenerated).
- Split result, the decision: REFUSE `MultipleSolids { solids }` by name for now. A derived id (`plate.1`) would be a
  body name that is written on no line, so no later `into=`, `on=` or Op could name it without a naming rule (RD-2 / M2
  own names; the reader's rule is "every reference is a text id declared on an earlier line"); refusing keeps every body
  a document id and shows the person the split at its line. Keeping both pieces under document-declared names is owed
  (VUG-DOC-BOOL-SPLIT), with multi-body (G16). The same refusal covers a `boolean op=union` of disjoint bodies.
- Empty result: REFUSE `EmptyBody` (a body with no material; brep_core's `properties` would refuse it anyway,
  `mass.rs:185`).
- For every existing document (no `Combined`, no `Boolean`) `bodies` is exactly the face's `live_solids` view and
  `solids`, `failures`, `program` are unchanged (the 77 existing tests are the witness).

### Diff (diff.rs)

- `ordered` gains `Combined` and `Boolean` (replay reads their order: a moved boolean is a `Moved`). Everything else
  comes through the existing generic road: `~ extrude hole as: (none) -> cut`, `~ extrude hole into: (none) -> plate`
  (an absent `as=` is the default `new`, written `(none)` as every optional key is), `~ boolean b1 b: pin -> boss`,
  `~ boolean b1 op: union -> difference`. Tested exactly.

## What I will NOT duplicate

brep_core's booleans (called, never re-implemented); brep_core's `Op` (the value type; no doc_core enum); the
extrude / revolve build (one `sweep` fn serves the bare and the combined statement); `State::target` / `ref_word` (the
body check composes them); the writer's `W` helpers; diff's generic field road; `Fault::Brep` (the brep_core refusal is
passed through, never renamed); `edit_step` (untouched; the slot rule runs after it); the `Upstream` convention.

## The data that moves, and its lock

Values only: `&Doc` in, `Replay` out; the body table is a local `Vec` in `replay`. No shared state, no lock.

## Files and the one-line shape of each change

- `unaos/libs/cad/doc_core/src/lib.rs` — `Stmt::Combined`, `Stmt::Boolean`, their `id` / `refs` arms; `What::IntoOnNew`
  / `SameBody` / `Consumed`; `COMBINES` / `BOOL_OPS`; `pub use replay::BodyOut`; module-doc bullet.
- `unaos/libs/cad/doc_core/src/lex.rs` — `State.bodies`, `State::body`, `as=` / `into=` in the extrude / revolve arm,
  the `boolean` arm.
- `unaos/libs/cad/doc_core/src/write.rs` — the `Combined` and `Boolean` arms.
- `unaos/libs/cad/doc_core/src/replay.rs` — `sweep` (the existing arm factored, unchanged behaviour), the body table,
  the combine / boolean steps, the slot rule after `edit_step`, `BodyOut`, `Replay::bodies`, three `Fault` variants and
  their Debug words.
- `unaos/libs/cad/doc_core/src/diff.rs` — `ordered` +2 variants; module-doc line.
- `unaos/libs/cad/doc_core/tests/bool.rs` — new (below).
- `unaos/libs/cad/README.md` — the doc_core row gains the body clause and SR1332.
- `docs/dev/blueprint/vug.md` — VUG-DOC row: one clause appended by exact-substring insert (`VUG-DOC-BOOL BUILT by
  SR1332 (...)`), quoted in the commit body; `wc -l` stays 52.
- `docs/dev/LEDGER.md` — SR1332 at the END of the table (7 cells, owner `rmbp (Vug)`, status `fixed-unflown — ...`).
- `docs/dev/evidence/wave36-seat/vugdocbool/` — design.md, baseline and after suite logs, gates log, mutation logs,
  the older-reader witness, the ledger-check counts (.md / .txt).
NOT touched: brep_core, sketch_core, geom_core, make_core, vug-view, tools/*, kernel, unaos/crates, Cargo.toml,
Cargo.lock, docs/dev/exec-branches.txt.

## Tests (tests/bool.rs, doc_core's style: documents as text constants, replay, closed forms in comments)

Every volume is checked against its closed form (cylinder V = pi r^2 h, box V = l w h) AND, where stated, against
brep_core's own `properties` on the direct core call; the tolerance each MEETS is measured on the first run, then pinned
in the test (the pinned bound >= the measured error, the measured number in the comment and the ledger row).
1. `a_plate_with_a_through_hole_replays_to_the_closed_form` — 40 x 30 x 10 plate (sketch at z=0, extrude 10); circle
   r=5 at (20, 15) on a sketch at z=-1, extrude 12 `as=cut into=plate` (the cutter passes both faces: a flush cutter is
   brep_core's coincident-face Contact, test 9). V = 40*30*10 - pi*25*10; area = 3800 + 50 pi; equal to `properties`
   of `difference(extrude(plate), extrude(pin))` on the direct call; one body, id `plate`, at `hole`, `validate` ok.
2. `a_boss_joined_to_the_plate_is_the_sum_less_the_overlap` — circle r=5 at (20, 15) on z=5, extrude 15 `as=join`:
   V = 12000 + pi*25*15 - pi*25*5 = 12000 + 250 pi.
3. `a_common_with_a_through_cylinder_is_the_cylinder_in_the_plate` — `as=common`: V = pi*25*10.
4. `the_boolean_statement_gives_the_same_bodies` — plate and pin as two `as=new` bodies, `boolean b1 op=difference
   a=plate b=pin` (== test 1's volume, bit for bit), `op=union` with a boss body (== test 2), `op=intersection` (== test
   3); the operands leave `bodies`, `b1` stands alone.
5. `a_blind_pocket_is_the_plate_less_the_pocket` — rectangle 20 x 10 on z=6, extrude 5 `as=cut`: V = 12000 - 20*10*4.
6. `a_cylinder_cut_across_by_a_plane_is_the_shorter_cylinder` — body circle r=5 extrude 20; a 20 x 20 square on z=10
   centred on the axis, extrude 15 `as=cut`: V = pi*25*10 (the cut plane meets the cylinder face in a full circle).
7. `a_cut_brep_core_does_not_support_refuses_with_its_own_name` — the same cylinder, a box covering only x in [0, 10]
   above z=10 (the cut crosses the cylinder face partially): `Fault::Brep(Refusal::Unsupported(<brep_core's words,
   measured, e.g. "partial cut across a curved face">))` on the cut's line; the body leaves `bodies`; a later cut into
   the same body fails `Upstream("<that cut's id>")`.
8. `the_three_fixtures_round_trip_and_replay_to_identical_bytes_and_bodies` — tests 1-3 (and the boolean document):
   `write(read(t)) == t`, `read(write(d)) == d`, replay twice: `bodies` equal (ids, at, `Brep` ==) and volumes equal
   to the bit.
9. `every_body_refusal_names_its_line` — replay: a cutter covering the whole plate -> `EmptyBody`; a slot through the
   middle -> `MultipleSolids { solids: 2 }`; `boolean op=union` of two disjoint bodies -> `MultipleSolids { solids: 2 }`;
   a flush cutter (z 0..10) -> `Brep(Contact { what: "coincident faces", .. })`; a cut into a body whose opener failed ->
   `Upstream(<opener>)`; each by `(line, id, fault)`.
10. `every_read_refusal_of_the_body_keys_names_line_and_column` — `into=` undeclared (`UnknownRef`), `into=` a body
    declared on a LATER line (`UnknownRef`), `into=` a sketch and `into=` a cutting feature (`WrongTarget`), `into=` with
    no `as=` and with `as=new` (`IntoOnNew`), `as=cut` without `into=` (`MissingKey("into")`), `as=drill`
    (`BadValue { key: "as" }`), `op=xor` (`BadValue { key: "op" }`), `a=` and `b=` one body (`SameBody`), a body an
    earlier boolean consumed (`Consumed { body, by }`).
11. `diff_names_as_into_and_the_boolean_operands` — the exact `Diff::text` lines for an `as` / `into` change, a boolean
    `b` change, an `op` change, and a boolean moved after an extrude (`> boolean b1 moved 2 -> 3` shape).
12. `an_existing_document_has_one_body_per_feature_and_an_edit_stands_in_its_place` — the cube + fillet document of
    tests/doc.rs's shape: `bodies` == [`x` at `f1` with the fillet's Brep]; DOC_A-shaped: one body per extrude /
    revolve, equal to `solids`.
13. `a_combined_statement_built_in_code_around_a_point_refuses_not_sweep` — `Fault::NotSweep` by line.
Guards: every existing doc_core test unchanged (77 at this sha), and the name sets of `cargo test -p doc_core -p
sketch_core -p brep_core -p make_core -p geom_core -p mesh_core -p vug-view -p photo -p scan -p doc_host` before and
after identical apart from the tests added (the consumers prove the new variants compile in every caller).
Go-red by mutation, each logged .txt and the file restored byte-identical by sha256: (m1) `COMBINES` `cut` mapped to
`Op::Union` -> tests 1 / 8 red; (m2) the `IntoOnNew` check removed -> test 10 red; (m3) the `MultipleSolids` check
removed -> test 9 red; (m4) `ordered` without `Boolean` -> test 11 red. no_std: `cargo check -p doc_core
--no-default-features` rc 0, go-red by a temporary `std::string::String` probe in lib.rs (rc != 0), restored by sha256.
`./arroyo gates` from unaos/ before the commit (deps the known red); `bash unaos/scripts/ledger-check.sh` RED count
before and after (my row adds none).

## What the next arcs need from this one

F1 / F3 (face): read `Replay::bodies` instead of journal.rs `live_solids` (the face's copy of the rule retires); the
cut / join pull writes `Stmt::Combined`; the tree shows `as` / `into`. D2 / M2 (names, RD-2): after a cut both
operands' edges carry the same generator words (`extrude side 0 k` from the plate and from the cutter), so a fillet on a
combined body can meet `AmbiguousEdge` until names carry their source. VUG-INTENT (owed, not this arc): intent / suggest
read `Replay::solids` (every statement's solid), so a document WITH a cut shows them the pre-cut opener too; the suggest
rule that proposes a pocket as a new extrude (VUG-DOC-CUT, VUG-PHOTO row) can now propose `as=cut`. VUG-DOC-BOOL-SPLIT:
keep both pieces of a split body under document-declared names.

## MEASURE (the seat, 2026-12-03) and how each condition was met

MEASURE: PASS — the seat's verdict is quoted whole in the commit body. Rulings: `Stmt::Combined` accepted; `MultipleSolids` /
`EmptyBody` accepted for this arc, VUG-DOC-BOOL-SPLIT owed. Conditions, as built:
- (a) THE FLUSH CUTTER: brep_core's coincident-face refusal (`unaos/libs/cad/brep_core/src/bool.rs:396`) reaches the document
  as `Fault::Flush { refusal, hint }` — the brep_core `Refusal::Contact { what: "coincident faces", .. }` kept whole, never
  renamed, with `doc_core::FLUSH_HINT` = "the cutter's end is flush with a face of the body: extend it past the face"; its
  Debug words `Brep(Contact { .. }): <hint>`; test `every_body_refusal_names_its_line` keeps the flush case; VUG-BREP-COINCIDENT
  named first owed in the ledger row and the hand-back.
- (b) `every_existing_fixture_draws_the_bodies_the_face_draws_today`: every complete `vug-doc version=1` literal in the
  existing doc_core test sources (15 read, 8 with a solid, pinned) replays to `Replay::bodies` equal to vug-view's
  `live_solids` (journal.rs:566) + `live_outs` (journal.rs:591), transcribed in the test as the reference.
- (c) `older-reader.txt`: the cut's doc_core on the three spellings, exact refusals.
- (d) `a_fillet_on_a_cut_body_meets_ambiguous_edge_until_names_carry_their_source`: `AmbiguousEdge("extrude sweep 0 0")`
  today, marked as the test M2 / D2 must flip.
- (e) brep_core, sketch_core, geom_core, make_core, vug-view, tools untouched; one condition-driven touch inside the grant:
  `doc_core/src/intent.rs` `fault_name` gains the four new Fault words (its match is exhaustive).
