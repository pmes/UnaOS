# VUGFACEBODIES (VUG-FACE-BODIES + VUG-FACE-PARAMS, plan lane F, LEDGER SR1340): design

Cut: exec-rmbp-vugfacebodies @ f3bf6382e (worktree /home/user/exec/vugfacebodies, clean).

## ALIGN

(a) CODEX §2 handler: **Vug** (3D) — "CAD viewing, editing, and CAM/Slicing" (docs/CODEX.md §2 table). What this arc is FOR:
the face shows what the design document says (a cut, a join, a boolean, a param-driven feature all draw) and an edit in the
face never destroys the document's intent (expressions, cuts). Seam: `shared-core` (the face core).

(b) BP-shape-2 / BP-handlers-4 / R104: the ONE core is the existing `unaos/libs/cad/vugface_core` (no_std + alloc,
forbid(unsafe_code), geom_core / mesh_core / sketch_core / brep_core / doc_core / palette_core by path, libm). NO new
crate. Callers: `vessels/vug-view` (host face, links it today: `vessels/vug-view/src/journal.rs:8` re-exports
`vugface_core::journal::*`) and `unaos/crates/user-vug` (UnaOS face, when the bench builds F2; it links nothing today,
plan §1.0). What each face calls and shows (identical on both, every line in the core):
- `view::View::input` (`Input::Key` / `Press` / `Move` / `Release`): the tree panel (`t`), Up / Down, Enter on a row,
  the typed value or expression, Enter / Escape, `u` / `U`, the sketch tools and the pull, unchanged entry points.
- `journal::Journal::load` (the open road both faces already call; host `vessels/vug-view/src/lib.rs:227`):
  a cut / joined / boolean / driven document opens and its body is drawn.
- `raster::render`: the body drawn is doc_core's `Replay::bodies` (the plate shows its hole).
- NEW pub in the core: `journal::bare(&Stmt) -> &Stmt` (THE statement reader under `Stmt::plain` and a `Combined`'s
  feature) and `journal::live_bodies(&Doc, &[Failure], Option<&Replay>) -> Vec<BodyOut>` (THE body list); the panel's
  Param / driven rows (`Journal::rows`), the expression edit (`key` / the commit), the param preview, the refused row.
Lines outside the core: `vessels/vug-view/src/deviation.rs` only, and only because this arc DELETES the core fns it
calls (`live_solids`, `live_outs`) and fixes the one variant reader there: (1) `design` builds `design_of` from
`journal::live_bodies` (`(b.at, &b.brep)`) instead of `live_of` (deleted); (2) the corner's `solids=<n>` reads a count
`design` already measured (a `Map::solids` field set at the one `Map` literal, `deviation.rs:151`) instead of calling
`live_solids` per paint; (3) `journal_body` reads through `journal::bare` (a driven / combined document is not
`JournalEmpty`). No behaviour is added to the host; F1-DEVIATION (owed) still moves that file into the core.
Nothing in doc_core / brep_core / sketch_core / geom_core, no kernel, no unaos/crates.

(c) Rows kept, each checked against the diff:
- BP-shape-2 (`docs/dev/blueprint/shape.md`): the behaviour lands in the shared core both faces link; KEPT.
- BP-handlers-4: host face and on-UnaOS face share ONE no_std core; the host diff is caller adaptation only; KEPT.
- BP-vug-1 (f64 geometry): no new geometry maths; bodies come from doc_core replay (f64), the f32 conversion stays at
  mesh_core's buffers through the unchanged `extrude::Body::from_breps`; KEPT.
- BP-vug-2 (one Tol): the only comparison added (an open-sketch statement "unchanged") is doc_core `diff` under the
  document's `Tol`; no epsilon of the face's own; KEPT.
- BP-vug-3 (the design holds the Make): Op / machine statements are read through `bare` and kept byte-identical by
  `record`; nothing writes a Program; KEPT.
- BP-vug-4 (pure core): no I/O, no clock; alloc only; KEPT.
- BP-vug-6 (the native document is text a diff can read): every face edit goes through doc_core's writer / reader;
  the expression is kept, never its value; KEPT.
- BP-vug-7 (AI proposes, geometry disposes): a person's row edit enters through the same `doc_core::apply` road a
  proposal does; the photo road is untouched; KEPT.
- BP-vug-5 untouched (scan); not in the diff.
New blueprint invariant (so a clause, by exact substring, on the face row `- VUG-FACE-1 (LEDGER SR470)` after its
VUG-FACE-CORE clause): "the face's body list is doc_core's `Replay::bodies` (no body rule in a face) and a face writer
leaves every statement it was not asked to change byte-identical".

(d) LAWS: §3 (one arc, the ledger row at the table's end, commit on the executor branch), §4 (Opus executor, builds and
proves its own fixture, no battery), §5 (verification by execution: closed forms, go-red by mutation, counts with
their sha, no pipe on a verdict), §8 / R131 (this design before the first edit).

## Measured at f3bf6382e (read whole: vugface_core src/ + tests/, doc_core lib.rs / replay.rs / intent.rs / expr.rs,
SR1332 / SR1334 tests, vessels/vug-view src)

Suites (one run, `cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core
-p doc_core -p palette_core -p vugface_core -p vug-view`, target dir tgt-vugF, EXIT read from the log): see the
BASELINE block at the end (filled from the log before sending).

The face reads statements by VARIANT (every site below misses `Stmt::Driven` and / or `Stmt::Combined` / `Boolean`):
- `vugface_core/src/journal.rs:128` `open_sketch`: `matches!(s, Stmt::Sketch {..})` and `Stmt::Extrude { sketch } |
  Stmt::Revolve { sketch }`: a sketch closed by a Combined or a Driven extrude is taken as OPEN, so `regenerate` sets
  `closed = j` and `record` (`:303`) rewrites `stmts[j..]` from the face: the destroy-intent defect (b). A driven
  sketch statement is not seen at all.
- `:150` `regenerate`: the sketch scan `:166-182` (`Stmt::Point/Line/Circle/Arc/Constraint` by variant; a driven point
  is no slot), the solids `:156` through `live_breps` -> `live_outs` -> `live_solids` (`:570`: `Stmt::Extrude |
  Stmt::Revolve` push, `Fillet | Chamfer` replace): a Combined is no body, so the plate-with-hole draws UNCUT (defect a)
  and a driven extrude draws NOTHING.
- `:209` `value` / `:226` `with_value` / `:432` `commit_value`: literal-only edits by variant (a driven or combined row
  has no value; a Param row has none).
- `:389` `delete` (`Stmt::Point`, the origin `Fix`), `:603` `solid_stmts` (no Combined / Boolean / Driven: a failure on
  a cut counts as a non-solid fault and is CARRIED, not refused), `:633` `record_edit` (`live_solids`), `:855`
  `fix_choices` (`Stmt::Constraint`, `Stmt::Op`, `Stmt::Machine`), `:1095` `ref_fixes` (`RefKind::holds` on the raw
  statement), `:1183` `solid_fixes` (`Stmt::Extrude | Stmt::Revolve`).
- `:297` `rows`: the writer's lines (Combined / Boolean rows already read `as=cut into=plate`, `boolean b op= a= b=`;
  a Param row reads `param h value=(w*0.75)` with no value; a driven row shows the expression and no value).
- `view.rs:331` `View::key`: `fillet::key` (`f` / `F` open the edge tool) and the host's `key_first` run BEFORE
  `journal::key`, so an `f` typed into a row edit would open the edge tool.
- No preview road for a row value edit exists today (`journal::key` only buffers through `type_pair`; the pull's
  `Pull::preview` and the edge tool's note are other roads). So the param preview is new and uses `replay_with`.
- How a failing statement is shown today (kept, ONE way): a failure on a statement a solid reads refuses
  `regenerate` with `line N: <Fault Debug> <id>` (`:154`): the open is refused, an edit is refused with that text in
  the note row (refusal colour) and nothing changes; a NoProfile / NoSuchEdge / AmbiguousEdge root and its Upstream
  chain are HELD (`hold`, `:1139`), carried, the row painted in the refusal colour, a fix card offered; every other
  failure (an Op naming no machine) is carried and its row painted. doc_core's `Fault` Debug already carries SR1332's
  words: `Flush` prints `Brep(<refusal>): <FLUSH_HINT>`, `EmptyBody`, `MultipleSolids(<n>)` (`replay.rs:575-595`).
- doc_core at this sha (pub API used, nothing missing): `Stmt::plain` (`lib.rs:274`), `Stmt::Combined` / `Boolean` /
  `Param` / `Driven` (`:251-261`), `Replay::bodies` / `BodyOut { id, at, brep }` (`replay.rs:80`, `:112`),
  `Replay::params` / `ParamOut` (`:114`), `replay_with` (`:146`), `apply` (`intent.rs:220`: the candidate document is
  re-read WHOLE by THE reader through `Doc::reread`; a statement whose id the document holds is REPLACED in place; any
  reader refusal, a dependant's included, is `Reason::Lex(Refusal)` and no document is returned: never half-applied),
  `Expr::parse` / `Expr::text` (`expr.rs:121`, `:106`), `write`, `diff`, `f64_text`, `held` statements' `Fault`.
- SR1332's `every_existing_fixture_draws_the_bodies_the_face_draws_today` (`doc_core/tests/bool.rs:438`, its reference
  `face_rule` at `:355`) proved `Replay::bodies` (`at`, `brep`) equals `live_solids` + `live_outs` on every fixture: the
  face rule it transcribes is what this arc RETIRES from the face. The test's copy stays in doc_core (not this arc's
  file, another executor is there); it becomes a frozen reference of a rule no face holds (owed to the D lane:
  VUG-DOC-BOOL-FACE-RULE-RETIRE, rename or drop it).
- `Body::from_breps` order = the order a face's tools append to (`sketch.rs:1512` the pull appends its brep;
  `fillet.rs:211` an edit replaces `breps[k]`) = replay's body order (a new body opens at the end; an edit / combine
  stands in its body's slot): so `BodyOut::at` by index IS the Body index rule `record_edit` needs.

## The mechanism extended, and what is NOT duplicated

Extended: the journal's ONE commit road (`adopt` -> `regenerate` -> `commit`, one snapshot, one `u`), `regenerate`'s
fault split (`split_faults` + `hold` + `standing`, unchanged), the panel painter (`paint_panel`), the row edit
(`Journal::edit` + `key`), the writer-line text road the fix cards use (`retyped` / `renamed`: edit the writer's line,
let THE reader read it).
Not duplicated: no body rule in the face (doc_core's `Replay::bodies`), no expression evaluator in the face (THE reader
evaluates, through `apply`; `replay_with` re-reads through it), no expression parser (`Expr::parse`), no unwrapping
other than `Stmt::plain` (+ the Combined's `feature` field), no tolerance (doc_core `diff` under the document Tol), no
second edit road (literal and expression edits and Param edits all enter through `doc_core::apply` then `adopt`).

## Files and the shape of each change

1. `unaos/libs/cad/vugface_core/src/journal.rs`
   - NEW `pub fn bare(s: &Stmt) -> &Stmt`: `s.plain()`, and a `Combined`'s `feature`. Every statement reader of the
     face goes through it: `open_sketch`, `regenerate`'s sketch scan, `value`, `delete`, `solid_stmts`, `fix_choices`,
     `ref_fixes`, `solid_fixes`.
   - DELETED `live_solids`, `live_outs`, `live_breps`. NEW `pub fn live_bodies(doc, faults, rep: Option<&Replay>) ->
     Vec<BodyOut>`: `rep.bodies` when no statement is held (`held_roots(faults)` empty), else
     `replay(&standing(doc, faults)).bodies` (the held chain dropped: the SR598 picture, a held fillet's body shown
     unfilleted). `regenerate` draws `live_bodies(doc, &faults, Some(&rep))`; `record_edit`'s `on` is
     `live_bodies(&self.doc, &self.faults, None)[brep].at` (one replay per committed edge edit).
   - `solid_stmts`: an extrude / revolve / fillet / chamfer / boolean read through `bare` (so a Combined and a Driven
     feature count, its sketch named); a failure on a cut is a solid's failure: refused by `line N: <fault> <id>`,
     SR1332's `Flush` hint and `EmptyBody` / `MultipleSolids` text included, exactly as any solid failure today.
   - `record`: (i) the tail after `closed` keeps every statement that is not the open sketch's own (a param, a machine,
     an Op appended after the sketch) byte-identical, before the face's sketch block; (ii) an open-sketch statement the
     document holds as `Driven` (or a driven Sketch line) is written back as the document's own statement when the
     face's writing of it is unchanged from the face's writing at the last regenerate / record (`Open::base`, compared
     by doc_core `diff` under the document Tol): only a statement the person moved (a drag, a dimension) loses its
     expression to the face's literal. With (b) fixed, a document whose sketches are all closed has no open sketch
     and a new sketch is appended behind every statement untouched.
   - Rows (`Journal::rows`): a Param row `param <id> = <expr> = <value>` (a literal param `param <id> = <value>`); a
     driven row the writer's line (expressions as written) then ` = ` and each driven slot's evaluated value
     `<key>=<v>` (`<key>.<at>=<v>` for at > 0) in Slot order, read off the writer's line of the plain statement; every
     other row unchanged (Combined / Boolean rows already show `as=` / `into=` / `op= a= b=`); upper-cased as today.
   - The row edit: `value` reads through `bare` and a Param's value (Enter opens an edit on a param row, a driven row,
     a cut's row). THE ENTRY RULE: the buffer takes `type_pair`'s keys exactly as today while it holds a number (the
     existing digit / chamfer pair rows unchanged), and also an expression's characters (ASCII letters and digits,
     `_ . + - * / ( ) ,`); Enter: a number or pair (`parse_pair`) is a LITERAL; anything else is parsed WHOLE by
     `Expr::parse` (so `w/2` and `(w/2)` are the same tree; a bare literal tree such as `(40)` is a literal); a parse
     refusal is shown by name at the row and nothing changes. A literal on an angle row is degrees (today's rule); an
     expression is the document's own unit (radians: `deg(30)` for degrees), stated in the panel's help text line.
     The commit builds ONE line: the writer's line of the statement with the value key's token(s) replaced (`value`
     for a param; `d` / `r` / `angle` / `length` / `d1` + `d2`), the literal's token taken from the writer's line of
     `with_value(bare, v)` (today's sign / degree / chamfer rules, unchanged), an expression's as `(<Expr::text>)`;
     then `doc_core::apply(&doc, Proposal { stmt: line })` (THE one road; the same id replaces in place; every
     dependant is re-evaluated by THE reader) and `adopt` (regenerate, one snapshot). Refusals by name: `apply`'s
     `Reason::Lex` (e.g. `DivisionByZero` at a dependant's line, `UnknownRef` of a later or missing param) is shown at
     the statement on the refusal's line (`Journal::refused: Option<(usize, String)>`, painted in the refusal colour
     with ` ! <WHAT>` after the row, cleared by the next commit / edit / step / load) with the note `line N: <What>`;
     a replay refusal of the new document is `regenerate`'s, as today. In every refusal the document, the body and the
     snapshots are unchanged (apply returns no document; adopt commits only after regenerate).
   - THE PARAM PREVIEW: while a param row's edit buffer parses (a literal, or an expression whose value THE reader
     gives through `apply` on a copy), the drawn body is `replay_with(&doc, tol, &[(id, v)])`'s bodies (no solid
     failure, else the committed body and the note names it); the document's text is untouched until Enter; Escape
     (or a key that closes the edit) restores the committed body (`Journal::preview: Option<Option<Body>>`, the body
     the preview stands in for).
   - Undo / redo: a param or driven-value edit is ONE `adopt` = one snapshot: one `u` restores the bytes, one `U`
     re-applies (the existing `step`).
2. `unaos/libs/cad/vugface_core/src/view.rs` `View::key`: an open row edit takes every key first (a field, as the
   host's Save As field does), before `fillet::key` and `key_first`; nothing else in the order moves.
3. `unaos/libs/cad/vugface_core/tests/bodies.rs` NEW (driven only by `Input` on `View<()>`, the document handed in by
   `Journal::load` as tests/heap.rs and the host's `open_doc` hand it).
4. `vessels/vug-view/src/deviation.rs`: the three adaptations named in (b).
5. `unaos/libs/cad/README.md` the vugface_core row; `docs/dev/LEDGER.md` row SR1340 at the table's end;
   `docs/dev/blueprint/vug.md` the one clause on the VUG-FACE-1 row (exact substring after the VUG-FACE-CORE clause's
   `F2 (user-vug links the core: the bench's leg).`); `docs/dev/evidence/wave36-seat/vugfacebodies/` (design.md, the
   suite / gates / ledger logs, the go-red logs) as .md / .txt.

The pull and the sketch tools on a document with a cut / params (item 6): they append their statements and touch nothing
else (the open-sketch fix plus `record` (i)); a pull on the cut body extrudes a NEW body from a sketch on its face
(`extrude x<n>` as=new, appended), never an edit of the opener or the cutter: tested. The edge tool on the cut body
names `on=<the cut's id>` (the body's `at`), which replay reads (its edge names are SR1331's).

## Tests (tests/bodies.rs; references named in each test; tolerances measured on the first run, then pinned)

Fixtures are SR1332's through-hole plate (`doc_core/tests/bool.rs` `through_hole`, 40 x 30 x 10, r 5 at (20, 15),
cutter z -1 length 12) and SR1334's `PLATE` (`doc_core/tests/param.rs`), copied as text.
- DRAW: the through-hole plate opens with no open sketch and draws ONE body, volume 40*30*10 - pi*25*10 (closed form,
  prism minus cylinder) within the pin; top view (`7`) at 400 x 300: the pixel inside the hole equals the same pixel of
  the frame with no body (the ground seen through the hole), the pixel on the plate equals the lit colour of the
  triangle the pick finds there; the frame's FNV-1a pinned. PLATE opens, one body at w h t - pi r^2 t (w 40), rows
  text pinned (Param rows `id = expr = value`, driven rows with their values, the cut row's `as=cut into=plate`).
- EDIT: PLATE, `t`, Up to the `param w` row, Enter, `80`: the preview body's volume is the closed form at w = 80 while
  `write(doc)` is still PLATE; Enter: volume at 80, `diff` text exactly `~ param w value: 40 -> 80`, every other line
  byte-identical; `u` restores PLATE byte for byte, `U` re-applies. The plate extrude row (`length=(t)`) typed `t*2`:
  the line reads `length=(t*2)`, volume 40*30*20 - pi*25*11 (the blind hole: cutter z -1 to 11); one `u` back; typed
  `20`: the literal `length=20`. A bad expression `t*` is refused by name (`BadExpr`), `q+1` by THE reader's
  `UnknownRef("q")`, each shown at the row, document / body / snapshot count unchanged. PLATE plus
  `param g value=(t/(w-50))`: `w` = 50 refused `DivisionByZero` at g's row, nothing changed.
- INTENT: on PLATE, one more line in a new sketch (the line tool, beside the plate): every Param / Driven / Combined line
  byte-identical, the new sketch appended after them (the destroy-intent regression); an OPEN driven sketch (params +
  a driven point, no feature): a new line drawn in it keeps the driven lines byte-identical; on the through-hole plate a
  rectangle pulled 5 (typed): `diff` holds only Added entries, two bodies, the summed volume the closed forms.
- FAIL: the cut row's length typed `11` (the cutter's top flush with the plate's): refused `line 18: Brep(Contact {
  what: "coincident faces", .. }): the cutter's end is flush ... hole` (the note names it, document unchanged); a cut
  that removes the plate (EmptyBody) and one that splits it (MultipleSolids(2)) refuse their open by line and name.
- Every existing vugface_core test (23) and vug-view test (144) unchanged by name and count; the cube PNG sha256
  ca3c101ed7c4857bbc9e1456254d372ef06ecd11c63955bbf1d6d1f6f37fa1b2 still equal (vug-view's own test); tests/heap.rs
  under its pins or re-measured and stated.
- Go-red, one per table, each logged to a .txt with the file restored byte-identical (sha256 before / after):
  DRAW: `regenerate` drawing `rep.solids` (the old per-feature road) -> the hole test red; INTENT: `open_sketch` back to
  variant matching -> the regression test red; EDIT: the commit writing the literal value instead of the expression ->
  the expression test red; FAIL: `solid_stmts` without Combined (the cut carried, not refused) -> the flush test red.
- `cargo check -p vugface_core --no-default-features` rc 0 (its no_std proof, as at SR1326) with a go-red (a `use std`
  in the crate fails it); `./arroyo gates` before the commit (25 gates, `deps` the one known red); ledger-check RED count
  before and after, the row adding none.

## What F3 (the cut / join pull, the next face arc) needs from this one

`journal::bare` (read any statement), `live_bodies` (the body list in Body order: each body's `id` is the `into=` a cut
/ join pull writes, its `at` the statement standing in it), the `apply`-then-`adopt` edit road (a pull below a face would append `extrude <id> ... as=cut into=<body id>`
through the same road), `record`'s keep rule (a pull never rewrites a statement it did not make).

## BASELINE (measured at f3bf6382e, log base.log, EXIT 0)

`cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p doc_core
-p palette_core -p vugface_core -p vug-view`: 433 passed / 0 failed / 0 ignored over 52 result lines. Per crate:
brep_core 73, doc_core 105 (bool 15, diff 10, doc 24, from_sketch 4, intent 14, intent_scan 25, param 13),
geom_core 38, mesh_core 30, palette_core 0, sketch_core 20, vug-view 144 (deviation 43, fillet 9, journal 22, photo 46,
sketch 12, view 12), vugface_core 23 (face 14, heap 1, leaves 8). (The plan's "381 over ten crates" was another set at
99a98dab6; these are this arc's dependency set at its cut.) ledger-check at the cut: GATE-LEDGER RED 2960 findings.

## MEASURE (the seat's reply, built as ruled)

MEASURE: PASS — the body list becomes doc_core's replay, every reader goes through `bare`, the variant-matching fns are
deleted, edits commit through the one apply road, and the destroy-intent defect has its own regression. Rulings built:
R1 one angle unit on the glass, degrees (a typed angle expression is stored `(deg(<typed>))`, shown back `(X)°`; any
other stored angle expression shown with `rad`, never rewritten unless its row is edited; this replaces the design's
"an expression is radians" line); R2 a driven value is not dragged into a literal (the press on a driven point is
refused `driven by (<expr>): edit the row`; a record that would move a driven statement is refused and the face put
back). Conditions 1-7 are each a test or a hand-back line (tests/bodies.rs; suites.txt; gates.txt; ledger.txt).
