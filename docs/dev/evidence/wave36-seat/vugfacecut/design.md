# VUGFACECUT (plan lane F arc F3, the cut / join pull; VUG-FACE-EDGE-REF; VUG-FACE-ANGLE-ROWS; LEDGER SR1343): design

Cut: exec-rmbp-vugfacecut @ 102fff888 (worktree /home/user/exec/vugfacecut, clean: `git status --short | wc -l` = 0).

## ALIGN

(a) CODEX §2 handler: **Vug** (3D, "CAD viewing, editing, and CAM/Slicing"; docs/CODEX.md §2 table). What this arc is FOR
(Peter 2026-12-03, "the core of the CAD software to make models"): a person makes a hole, a pocket and a boss with the
pointer (the pull decides cut / join from the face it is drawn on and the way it goes, the person can override it), and
a fillet they place stays on the edge they put it on through an upstream edit. Seam: `shared-core` (the face core).

(b) BP-shape-2 / BP-handlers-4 / R104: the ONE core is the existing `unaos/libs/cad/vugface_core` (no_std + alloc,
forbid(unsafe_code), geom_core / mesh_core / sketch_core / brep_core / doc_core / palette_core / libm by path). NO new
crate, no new dependency, Cargo.toml / Cargo.lock unchanged. Callers: `vessels/vug-view` (host, links it today:
`vessels/vug-view/src/journal.rs` re-exports `vugface_core::journal::*`) and `unaos/crates/user-vug` (UnaOS, when the
bench builds F2; it links nothing today, plan §1.0). What each face calls and what it shows (identical on both; every
behaviour line in the core):
- `view::View::input` (`Input::Key("e")`, digits / `-` / `.`, `"o"` NEW, `"Return"`, `"Escape"`; `Press` / `Move` /
  `Release` for the drag and the edge pick): the pull's operation decided from the face and the direction, its label
  beside the pull (`CUT INTO PLATE 4`, `JOIN INTO PLATE 6`, `CUT THROUGH INTO PLATE`, `NEW 5`, a refusal ` ! <NAME>`),
  the live preview (section P), the commit as ONE statement set through `Journal::adopt`; the edge tool's source-word
  record; the tree's row text and row edit (length / operation / target).
- `raster::render`: the preview body and the label.
- `journal::Journal::load` (the open road, unchanged) and NEW `journal::Journal::save_text(&mut self) -> String` (the
  save's text: `doc_core::write(&doc_core::upgrade(&doc, doc.tol))`; the UnaOS face calls the same fn when it writes
  a file).
Lines outside the core, each face-only:
- `vessels/vug-view/src/lib.rs:255` (the host's save writes the file; std::fs): `let text = doc_core::write(&self.view.design.journal.doc);`
  -> `let text = self.view.design.journal.save_text();` (ONE host line; the text is made in the core, so the save half
  of VUG-FACE-OPEN-CORE is done; the open half stays owed).
- GRANT ASKED (G1, a test file outside FILES): `vessels/vug-view/tests/fillet.rs`, six SR518 / SR528 tests pin the INDEX
  form the edge tool records today (`matches!(s, Stmt::Fillet { .. })`, `edges == vec![<picked Name>]`), which is the
  defect VUG-FACE-EDGE-REF fixes. Measured at 102fff888: `drawn()` pulls a box through the face, so its body is the
  document's and the edge's reference mints: after this arc the record is `Stmt::Referenced`. Adaptation, names and
  count unchanged: `fillets` / `is_fillet` / the two `position` / `filter` matchers read through `vug_view::journal::bare`
  (which after this arc sees through `Referenced`, item 7); `f_two_enter_records_one_fillet_whose_replay_volume_is_the_bodys`'s
  `edges == vec![name]` becomes "the stored word is `doc_core::edge_word(doc, &brep.edge_ref(<the picked edge>))`"
  (the one flip, the SR1339 precedent); `Stmt::Chamfer` likewise. Without G1 this arc cannot keep the 144 green and do
  item 7: STOP-condition stated, not worked around.
- `unaos/libs/cad/doc_core/tests/bool.rs` (named by the brief): VUG-DOC-BOOL-FACE-RULE-RETIRE (item 9).
Nothing in doc_core/src, brep_core, sketch_core, geom_core, no kernel, no unaos/crates.

(c) Rows kept, each checked against the diff:
- BP-shape-2 / BP-handlers-4: every behaviour lands in vugface_core; the host diff is one save line (text from the
  core) and the G1 test adaptation; KEPT.
- BP-vug-1 (f64): the decision geometry is f64 on brep_core's Breps (`point_in_solid`, the face plane test, the far
  extent); f32 stays at mesh_core's buffers through the unchanged `Body::from_breps`; KEPT.
- BP-vug-2 (one Tol): every comparison names the document's `Tol` (`doc.tol`): the coplanar test is `tol.lin` /
  `tol.ang`; the probe step and the flush margin are each ONE named multiple of `tol.lin` (`cut::probe_step(tol)` =
  100 tol.lin, `cut::flush_margin(tol)` = 1000 tol.lin), no free epsilon; KEPT.
- BP-vug-3: Op / machine statements untouched (read through `bare`, kept byte-identical by the writer); KEPT.
- BP-vug-4 (pure core): no I/O, no clock in the core (the preview timing is measured with `std::time` in the TEST
  binary only); alloc only; KEPT.
- BP-vug-6: every document change goes through doc_core's reader / writer; the save is doc_core's `upgrade` + `write`; KEPT.
- BP-vug-7: a row edit (length / op / target) is ONE line through doc_core `apply` (the same road a proposal takes); KEPT.
- BP-vug-5: untouched (scan), not in the diff.
New blueprint invariants (so, by exact substring, clauses on the face row `- VUG-FACE-1 (LEDGER SR470)` after its
VUG-FACE-PARAMS clause, and the row's owed `VUG-FACE-ANGLE-ROWS` turned BUILT): "a face pull decides its operation from
the face it is drawn on and its direction, through ONE fn (`cut::touch`), and writes a combine as doc_core's
`Stmt::Combined`; a face-drawn combine's tool starts ONE flush margin behind the face until brep_core accepts
coincident faces (SR1337), in ONE fn (`cut::flush_margin`)"; "the edge tool records the source word (`edge_word` of
`Brep::edge_ref`), the save writes the upgraded document". On the VUG-DOC row the `owed VUG-FACE-EDGE-REF (...)` words
become `VUG-FACE-EDGE-REF BUILT by SR1343 in the VUG-FACE-1 row` (exact substring), so §5 says it once.

(d) LAWS: §3 (one arc; the ledger row at the table's end; commit on the executor branch), §4 (Opus executor, builds and
proves its own fixture, no battery), §5 (verification by execution: closed forms, go-red by mutation, counts with their
sha, no pipe on a verdict, the measurement scoped to its base), §8 / R131 (this design before the first edit).

## Measured at 102fff888 (read whole: vugface_core src/ + tests/; doc_core lib.rs, replay.rs, write.rs Combined /
Referenced / Arc, lex.rs as= / into= / `State::body`, intent.rs `apply`; brep_core names.rs API, bool.rs `:396`,
classify.rs `point_in_solid`; vug-view lib.rs save, photo.rs `extrude_road`, tests/fillet.rs; the SR1326-SR1328,
SR1331, SR1332, SR1334, SR1339, SR1340 commit bodies; vugfacebodies/design.md)

What the pull is today (`vugface_core/src/sketch.rs`):
- `Design::start_pull` (`:570`): the profile under the cursor (else the largest), its plane `face.plane` (a body-face
  sketch's frame is `Body::face_frame`, `extrude.rs:149`: z = the face's OUTWARD normal), `Pull { distance: 0 }`.
- `pull_motion` (`:626`): the signed distance along the plane normal at the cursor ray's closest approach;
  `typed_key` (`:1443`): a typed value is the signed distance (positive = along the sketch normal = out of a face).
- `pull_preview` (`:1516`): THE preview road today is the swept solid BESIDE the body: `extrude::extrude` +
  `Body::from_breps(body.breps + tool)` (no boolean: a pull into the plate draws the plate and a cylinder overlapping it).
- `commit_pull` (`:1530`) -> `record_face(Some(&pull))` (`:1501`) -> `Journal::try_record` (`journal.rs:379`): the open
  sketch written from the face (`write_face`), then `Stmt::Extrude { id: x<n>, dir: ±plane.z, length: |d| }` (always a
  NEW body), `commit` with NO regenerate; the body is the preview. One snapshot.
- The host photo road builds a `Pull` by struct literal (`vessels/vug-view/src/photo.rs:874`) and records through
  `Journal::record(face, pull)` (`:876`): so `Pull` and `record` stay as they are (a new field would break the host).
What the document and the cores give (pub API used; nothing missing):
- `Stmt::Combined { feature, op: brep_core::Op, into }` (`doc_core/src/lib.rs:260`), written `<feature line> as=<w>
  into=<b>` (`write.rs:373`); the reader names a body ONLY by the statement that opened it (`lex.rs:700`, `State::body`
  `:383`: `UnknownRef` / `WrongTarget` / `Consumed { body, by }`; `IntoOnNew`, `MissingKey("into")` `:691-694`), so
  `into=` is always a `BodyOut.id`.
- `Replay::bodies` / `BodyOut { id, at, brep }` (`replay.rs:94`, `:126`); `combine` (`:932`) holds the body on any failure
  (it leaves `bodies`), its fault at the cut's line: `Flush { refusal, hint }`, `EmptyBody`, `MultipleSolids { solids }`,
  `Brep(<brep_core refusal>)` (`settle` `:903`); `journal::regenerate` refuses a solid's failure as `line N: <Fault Debug> <id>`.
- brep_core refuses ANY coincident face pair (`bool.rs:396`, `Contact "coincident faces"`), not only a flush far end.
  PROBE (below) measured it: a pocket or a boss sketched ON the top face refuses Flush at its START cap. SR1332's own
  fixtures avoid it (the through cutter runs z -1 to 11, the boss starts at z 5, the pocket's sketch at z 6). So the
  brief's (4)(b) "a typed depth less than the thickness is a blind pocket" does not hold on this base without the margin
  at the near face too: this design extends (4)(a)'s ONE margin switch to BOTH ends (decision D1 below).
- `brep_core::point_in_solid(&Brep, Vec3, Tol) -> Result<Where, Refusal>` (`classify.rs:496`; `Where::{Inside, Outside,
  Boundary}`): the face-side classification (no point-in-face fn is public; none is written in the face).
- `doc_core::edge_word(&Doc, &Ref) -> Option<String>` (`replay.rs:691`), `Brep::edge_ref(u32) -> Result<Ref, NameRefusal>`
  (`names.rs:662`), `doc_core::upgrade(&Doc, Tol) -> Doc` (`replay.rs:703`), `Stmt::Referenced { edit, edges }`
  (`lib.rs:276`, written by `write.rs:344`), `Fault::SourceGone { name, source, entity }` (`replay.rs:78`).
The face's readers miss `Stmt::Referenced` today (`journal.rs:149` `bare` unwraps Driven and Combined only):
- `value` / `value_keys` / `with_value` / `solid_stmts` / `angle_row` match `Stmt::Fillet` / `Chamfer` by variant: a
  source-form fillet row has no value (Enter says `no value`), and its failure is not a solid's: `split_faults` carries
  it, `held_roots` does not hold it (SourceGone is no `root_kind`, `:1307`), so `live_bodies` returns `rep.bodies`
  where `stand` (`replay.rs:1002`) HELD the body: a SourceGone fillet makes the plate vanish from the face today.
- `fillet::record` (`fillet.rs:264`) writes `Stmt::Fillet { edges: vec![edge.name] }` (the index form).
- The save: `vessels/vug-view/src/lib.rs:255` `doc_core::write(&journal.doc)` (the text is made in the host).
- Angle rows (`angle_row` `:1416`, `row_text` `:1448`): a revolve's `angle` and an angle constraint only; an arc's
  `start=` / `end=` show radians (VUG-FACE-ANGLE-ROWS, owed by SR1340).
Tests that pin what changes (measured): vugface_core tests/bodies.rs `PLATE_ROWS` (`:241`) pins the cut row's writer line
(changed by item 2's row form: the one vugface_core pin flip, declared); vessels/vug-view/tests/fillet.rs pins the index
form (G1). `every_tool_key_types_into_an_open_row_edit` (bodies.rs:428) reads every single-char key of SHORTCUTS: the
new `o` row keeps it true (an open row edit takes every key first, view.rs:335). vug-view tests/view.rs:311
`Help::pages(480) == 1`: SHORTCUTS 27 -> 28 rows, the panel holds 32 at 480 px: still one page.

## Decisions put to the seat (each with my recommendation; built as recommended unless the MEASURE says otherwise)

D1 (FLUSH, both ends). brep_core at this base refuses a combine whose tool shares a plane with the body at EITHER end
(measured, PROBE). The ONE switch `cut::flush_margin(tol: Tol) -> f64` returns `1000 * tol.lin` (1e-3 mm at the
default Tol) today, with a comment naming SR1337; a face-drawn combine writes its sketch statement `flush_margin` BEHIND
the face (against the pull direction: above the top face for a cut, below it for a join) and its length `depth +
flush_margin` (a through cut `thickness + 2 flush_margin`). Volumes are exact (the extra tool is outside the body for a
cut and inside it for a join: PROBE). When SR1337 lands the fn returns 0 and the same code writes the sketch on the face
and the exact depth; the pinned test (`the_flush_margin_is_today_s_and_names_sr1337`) is the one line that flips. Cost,
said plainly: until then the document and the row show `length=4.001` for a 4 mm pocket and the sketch at
`o=[.. 10.001]`. Alternative: wait for SR1337 (this arc blocked). Recommendation: build it with the switch.
D2 (the tree row form, item 2): a combining row reads `<verb> <id> = <op> into <body>, <key> <value as written>` (+ the
driven suffix ` = length=12` as today), e.g. `EXTRUDE X0 = CUT INTO PLATE, LENGTH 4.001`, `EXTRUDE HOLE = CUT INTO
PLATE, LENGTH (T+2) = LENGTH=12` (the brief's `extrude e2 = cut into e1, length 10`); a bare (new) row stays the
writer's line. This flips ONE line of SR1340's `PLATE_ROWS` (bodies.rs:258). Alternative: keep the writer's line (the
op is at the line's tail and clipped at the panel's 24 columns at 800 px). Recommendation: the brief's form.
D3 (the override's reach): `o` cycles new -> join -> cut -> common -> new only while a pull is open (the label shows the
choice); after the commit the tree ROW EDIT takes the words (`new` / `join` / `cut` / `common`, `into=<body>`, or both),
one line through `apply` (item 6). `o` on a tree row is not added (one road).

## The mechanism extended, and what is NOT duplicated

Extended: the pull road (`Design::start_pull` / `pull_motion` / `typed_key` / `pull_preview` / `commit_pull`), the
journal's ONE commit road for a history change (`Journal::adopt`: regenerate first, one snapshot), the row edit
(`edit_line` -> `apply_line` -> `adopt`), `bare`, `hold` / `root_kind` / `solid_fixes` / `fix_choices` (SR598-SR630's
held road and fix card), `row_text` / `angle_row` (SR1340's R1 rule), `fillet::commit` / `record` -> `Journal::record_edit`.
Not duplicated: no boolean in the face (the preview and the commit are doc_core's replay of the candidate document:
`regenerate` / `adopt`); no point-in-face or polygon classification of a body face (brep_core `point_in_solid`); no
body list (`live_bodies`); no name grammar or spelling (`Brep::edge_ref` + `doc_core::edge_word`); no upgrade rule
(`doc_core::upgrade`); no second edit road (every row edit is ONE line through `doc_core::apply` then `adopt`); no
second statement reader (`bare`); the sketch writer stays `write_face` / `doc_core::from_sketch`.

## Files and the shape of each change

1. NEW `unaos/libs/cad/vugface_core/src/cut.rs` (CHARTER: Vug, shared-core; the pull's operation; `pub mod cut` in
   lib.rs). Public API:
   - `pub enum PullOp { New, Join, Cut, Common }` with `next(self) -> PullOp` (the cycle), `word(self) -> &'static str`,
     `op(self) -> Option<brep_core::Op>` (Join Union, Cut Difference, Common Intersection; New None).
   - `pub struct Target { pub body: String /* BodyOut.id */, pub side: f64 /* +1 / -1: the body's material along the
     sketch normal */, pub far: f64 /* the body's farthest extent from the sketch plane on the material side, mm */ }`
   - `pub enum Touch { Free, On(Target), Many(usize) }`
   - `pub fn touch(bodies: &[doc_core::BodyOut], plane: &brep_core::Frame, profile: &sketch_core::Profile, tol: Tol) -> Touch`
     THE geometric test, stated: body B is touched when (i) one of its PLANAR faces is coplanar with the sketch plane
     under the one Tol (`|n_F x z| <= tol.ang` and `|(o - p_F) . n_F| <= tol.lin`), and (ii) at least one sample point q
     of the profile lies over B's material on exactly one side: `point_in_solid(B, q + s z)` and `point_in_solid(B, q - s z)`
     are Inside / Outside (material side +1) or Outside / Inside (side -1), s = `probe_step(tol)` = 100 tol.lin. The
     samples: the profile's area centroid and the points c + k (v - c), k in {1/4, 1/2, 3/4, 0.95}, v each vertex of the
     outer loop as `polygon` samples it (arcs 64 per turn), each kept only inside the profile (`inside` of the outer,
     outside every hole: sketch.rs's own two fns). A body whose touched samples disagree on the side is not touched.
     `far` = the max over B's vertices of `side * (v - o) . z`. Free: no body touched (a sketch plane that is no body's
     face, or a profile beside every body); On: exactly one; Many(n): n >= 2.
   - THE RULES, stated: Free -> New (today's pull, unchanged: the swept solid beside the body, recorded `extrude x<n>`);
     On(B) with the signed pull distance d: d * side > 0 (into B's material) -> Cut, else Join; a profile PARTLY on the
     face is On (the overlap decides; brep_core cuts / joins the part that overlaps); Many -> New, and `o` names it
     (`on <n> bodies`: only New); a sketch plane that is no face: Free.
   - `pub fn probe_step(tol: Tol) -> f64` (100 tol.lin) and `pub fn flush_margin(tol: Tol) -> f64` (D1, the ONE switch).
   - `pub struct Combine { pub touch: Touch, pub chosen: Option<PullOp> /* set by `o` */, pub refused: Option<String> }`
     with `op(&self, d) -> PullOp` (the chosen one, else the rule) and `written(&self, d) -> (f64 /* sketch shift along
     z */, f64 /* length */, bool /* through */)`: Cut with |d| >= far - tol.lin is THROUGH (length far + 2 margin; the
     drag snaps |d| to far and the label says THROUGH), a smaller depth is a blind pocket (length |d| + margin); Join /
     Common length |d| + margin; the sketch shifted `-sign(d) * margin * z` (the tool starts behind the face).
2. `unaos/libs/cad/vugface_core/src/sketch.rs`
   - `Design` gains `pub combine: Option<cut::Combine>` (Default None; read only while `pull` is Some; set by
     `start_pull` from `cut::touch(&live_bodies(journal), plane, profile, doc.tol)`, cleared by Escape / commit).
   - `typed_key` (pull branch): `o` / `O` cycles `Combine::chosen` (from the shown op; Free / Many: refused `no body
     under the profile` / `on <n> bodies`, shown, nothing changes) and re-previews; the rest unchanged.
   - `pull_preview` (section P): with a combine whose op is not New, the preview is the CANDIDATE document's replay
     (`Journal::candidate_combined` below, then `journal::regenerate`): its body, or on a refusal the committed body and
     `Combine::refused` = regenerate's `line N: <fault> <id>`; New keeps today's road byte for byte.
   - `pull_motion`: a Cut's |d| clamps to `far` (the through snap) before the preview.
   - `commit_pull`: a combine with op not New commits through NEW `Journal::try_record_combined` (below); on Err the pull
     STAYS OPEN with the refusal shown at it (nothing recorded; Escape closes it and the face is as before `e`); New:
     unchanged.
   - the overlay (`dimension_overlay`): at the pulled centroid the op label `<OP> [INTO <BODY>] <depth | THROUGH>` while
     a combine is on (the typed text when typed, as today), a refusal ` ! <NAME>` after it in the refusal colour.
3. `unaos/libs/cad/vugface_core/src/journal.rs`
   - `bare` also unwraps `Stmt::Referenced { edit, .. }` to `edit` (`value`, `value_keys`, `solid_stmts`, `with_value`,
     `angle_row`, the fix readers all see through it): a source-form fillet row is editable (its radius), its failure
     is a solid's.
   - NEW `pub fn try_record_combined(&mut self, face: &SketchFace, pull: &Pull, c: &cut::Combine) -> Result<Regen, String>`
     and its pure half `fn candidate_combined(&self, face, pull, c) -> Option<(Doc, Open, usize)>`: `try_record`'s writer
     (shared: the tail keep rule and the driven check factored into ONE fn both call, no copy) with the face's plane
     shifted by `written().0` along z and the closing statement `Stmt::Combined { feature: Extrude { id: x<n>, sketch,
     outer, dir: ±z, length }, op, into: target.body }`; committed through `adopt` (regenerate first: a refusal returns
     `Err(line N: <fault> <id>)` and NOTHING changes: bytes, snapshots, open maps); one snapshot.
   - `root_kind` += `Fault::SourceGone`; `solid_fixes` / `fix_choices`: a SourceGone offers ONE fix, `Remove(i)` through
     `Journal::delete` (the existing road), its text `remove <id>: the sketch <kind> <entity> this <fillet|chamfer>'s edge
     came from was deleted` (`<kind>` the verb of the newest undo snapshot's statement of that id: line / circle / arc /
     point, else `entity`); `fixable` follows.
   - Rows (D2): `row_text` gives a `Combined` (bare or driven) `<verb> <id> = <op> into <body>, <key> <tok>`; angles (R1)
     in degrees there too (`angle 90°`).
   - VUG-FACE-ANGLE-ROWS: `angle_row` / `row_text` also take an ARC's `start` / `end` (a literal `<deg>°`, a stored
     `deg(X)` `(X)°`, any other expression `(<e>)rad`; the driven suffix's values in degrees). Display only (an arc row
     has no value edit today; none added).
   - The row edit (item 6, D3): on a sweep row (`Extrude` / `Revolve`, bare / combined / driven) THE entry rule gains
     the words: a buffer of whitespace-separated tokens each `new` / `join` / `cut` / `common` or `into=<id>` is an
     operation / target edit (a param named `cut` is typed `(cut)`); the line is the writer's line with its `as=` /
     `into=` words replaced (`new` drops both); ONE line through `apply` -> `adopt`. The reader's refusals by name at the
     row (`Consumed { body, by }`, `UnknownRef`, `WrongTarget`, `MissingKey("into")`, `IntoOnNew`), nothing changed.
   - NEW `pub fn save_text(&mut self) -> String`: `upgrade(&doc, doc.tol)`; when it differs the journal's document becomes
     it (no snapshot: an upgrade is no design change, `diff` empty by SR1339's rule); returns `write(&doc)`. The host's
     `mark_saved(text)` is then equal to `write(&doc)`, so `dirty()` is false after a save.
4. `unaos/libs/cad/vugface_core/src/fillet.rs` `commit` / `record`: the word is minted on the SOURCE brep before the body
   is replaced: `src.find(edge.edge)` -> `src.edge_ref(e)` -> `doc_core::edge_word(&journal.doc, &r)`; the statement is
   `Stmt::Referenced { edit: Fillet / Chamfer { edges: [] }, edges: [word] }`; when edge_ref refuses or edge_word gives
   None the index `Stmt::Fillet / Chamfer { edges: [name] }` is recorded and the journal note says
   `index word: <reason>` (`Ambiguous` / `NotManifold` / `no entity`). `Journal::record_edit` assigns id / `on` through
   `Referenced` too.
5. `unaos/libs/cad/vugface_core/src/help.rs` SHORTCUTS += `("o", "while pulling: the operation (new / join / cut / common);
   the pull cuts into the body it is drawn on, joins away from it, a profile on no body is a new body")`.
6. `vessels/vug-view/src/lib.rs:255` (the one host line, (b)); `vessels/vug-view/tests/fillet.rs` (G1, if granted).
7. `unaos/libs/cad/doc_core/tests/bool.rs` (item 9).
8. README (vugface_core row), LEDGER row SR1343 at the table's end, vug.md (the clauses in (c)), evidence dir
   `docs/dev/evidence/wave36-seat/vugfacecut/` (design.md, suites, gates, ledger-check, go-red logs, probe output) as .md / .txt.

## P. The preview (measured, PROBE)

PROBE (a scratch crate outside the tree, path deps on this worktree at 102fff888, `cargo run` dev profile; log
probe.log, copied to the evidence dir): the 40 x 30 x 10 plate, a circle r 5 at (20, 15) on its top face.
- Flush: a pocket (cut down 4), a boss (join up 6) and an exact through cut (10) written ON the face each replay
  `Brep(Contact { what: "coincident faces", .. }): <FLUSH_HINT>`; with the tool starting 1e-5, 1e-4 or 1e-3 mm behind
  the face (length + margin, through + 2 margin) all three replay one body at 12000 - 100 pi (rel 3.1e-16), 12000 -
  250 pi (1.6e-16), 12000 + 150 pi (2.9e-16). D1 takes 1e-3 mm (1000 tol.lin: well clear of Tol, under any
  manufacturing step); the seat may choose 1e-5 (measured equal).
- `point_in_solid` at (20, 15, 9.999) Inside, (20, 15, 10.001) Outside, (20, 15, 9.99999) Inside, (20, 15, 10) Boundary;
  128 probes 2.0 ms (touch runs once per `e`, never per motion).
- Preview cost, 20 runs, median / max ms: the candidate document's replay 3.2 / 7.3, `Body::from_breps` 2.0 / 6.0;
  TODAY's pull preview road (extrude + `from_breps` of plate + tool) 23.5 / 31.6; `raster::render` at 800 x 600 378 /
  476 (the dev profile's per-frame cost, paid by every frame of either road). DECISION: the cut / join preview IS the
  candidate replay (about 5 ms against today's 23.5 ms: it does not lag where today's road does not); no overlay.

## 9. VUG-DOC-BOOL-FACE-RULE-RETIRE (doc_core/tests/bool.rs)

`face_rule` (`:358`) transcribes a face rule no face holds since SR1340; `every_existing_fixture_draws_the_bodies_the_face_draws_today`
(`:438`) compares `Replay::bodies` to it over the 15 fixture literals of doc.rs / diff.rs / from_sketch.rs / intent.rs /
intent_scan.rs. vugface_core tests/bodies.rs covers only the through-hole plate and PLATE, not those 15, so it is
REPLACED, not deleted: `face_rule` removed; the test renamed `every_existing_fixture_replays_the_bodies_stated_here`,
asserting for each fixture literal that reads the stated `(id, at)` list of `Replay::bodies` and each body's volume
against a stated value (closed form where the fixture is a prism, else the measured value to 1e-12 relative, named as
measured), and the READ_OK / WITH_SOLIDS counts. `doc_literals` stays. Go-red: a fixture's stated `at` flipped.

## Tests (vugface_core tests/cut.rs NEW; driven only by `Input` on `View<()>`; tolerances measured on the first run, then pinned; every reference named in the test)

Fixture: the 40 x 30 x 10 plate (s1 rectangle, `extrude plate`), opened by `Journal::load`; a circle drawn ON its top
face by events (`c` over the top face opens the sketch on `Body::face_frame`; press at (20, 15), drag, release) and
made r 5 by the dimension tool (`d`, the circle, `10`, Enter: Diameter).
PULL table:
- `a_circle_on_the_top_face_pulled_in_4_cuts_a_pocket`: `e`, `-4`, Enter: ONE pull's statements appended (the sketch
  block + `extrude x0 ... as=cut into=plate`; `diff` all Added, every earlier line byte-identical), one body, volume
  12000 - 100 pi (prism minus cylinder), the top-view pick at (20, 15) hits the floor z = 6 and at (5, 5) the top z = 10
  (the pixel there the picked triangle's lit colour), the row `EXTRUDE X0 = CUT INTO PLATE, LENGTH 4.001`.
- `dragged_past_the_far_face_it_snaps_through`: drag below the plate: label THROUGH, volume 12000 - 250 pi, the hole
  pixel the background (SR1340's probe), length written 10.002.
- `pulled_out_6_it_joins_a_boss`: `e`, `6`, Enter: `as=join into=plate`, volume 12000 + 150 pi.
- `a_rectangle_off_every_body_is_a_new_body`: today's pull (`extrude x<n>` bare, two bodies, the summed closed form).
- `a_partly_on_profile_cuts_the_overlap`: a circle r 5 at (38, 15) through: 12000 - (the circular segment area) 10.
OVERRIDE table: `o_cycles_the_operation_and_the_record_follows`: at `-4`, `o` x1 -> COMMON (label), Enter: `as=common`,
volume 100 pi; a second fixture `o` x2 -> NEW: bare extrude, two bodies (12000 and 100 pi); Free / Many: `o` names it.
REFUSE table (atomicity: bytes, undo depth, frame hash equal after Escape, as before `e`):
`cutting_everything_is_refused_at_the_pull` (a rectangle over the whole top face and past it, through: `EmptyBody`),
`a_cut_that_splits_the_plate_is_refused` (a slot across, through: `MultipleSolids(2)`), `a_brep_core_refusal_is_shown_by_its_own_name`
(the SR1332 rod fixture's partial cut across a curved face: `Brep(Unsupported(..))`), `a_target_a_later_boolean_consumed_is_refused_by_the_reader`
(row edit `into=<consumed>` -> `Consumed`).
TREE table: `one_pull_is_one_undo_step` (`u` restores the bytes before the pull, `U` re-applies);
`deleting_the_cut_restores_the_plate` (Delete on its row: 12000); `the_depth_row_edits_4_to_6` (typed `6.001`: 12000 -
150 pi; the row then `LENGTH 6.001`); `the_row_edit_takes_the_operation_and_the_target` (`join` -> join row; `new`).
EDGE-REF table: on PLATE (params): `f` at the (w, 0) vertical edge, `2`, Enter: the recorded line is `fillet f0 on=hole
edges=[<word>] r=2` with `<word>` = `edge_word(doc, edge_ref)` (pinned), volume plate - (4 - pi) 10; `param w` 40 -> 50
through its row: volume at w 50 minus the same fillet, and `point_in_solid` at (49.9, 0.1, 5) Outside, (0.1, 0.1, 5)
Inside (the fillet is on the (w, 0) corner, closed form); the fillet row's radius edit 2 -> 3 (the row editor sees
through Referenced). `deleting_the_source_names_source_gone_in_words`: a plate whose s1 holds a bore circle `s1c`
(the profile's hole), its top rim filleted r 1 by the edge tool (source word), Delete on the `circle s1c` row: the
document opens with the fillet HELD (the plate drawn, volume 12000), the card `remove f0: the sketch circle s1c this
fillet's edge came from was deleted`, Enter removes the fillet (one snapshot). (A LINE of the plate cannot be the
deleted source: deleting it opens the profile, the plate fails NoProfile and the delete road removes the fillet as an
`Upstream` dependant before any SourceGone; measured in the read of `Journal::delete`, `journal.rs:499`.)
SAVE: `the_save_writes_the_upgraded_document`: an index-form fillet document (`edges=[[extrude side 0 9]]`, bodies.rs's
fixture): `save_text` holds the source word, reads and re-opens to the same bodies (volume equal, `diff` empty),
`dirty()` false after `mark_saved`.
ANGLE: `arc_rows_show_degrees`: literal `START=0° END=90°`, a stored `deg(30)` `(30)°`, `(pi()/4)` `(PI()/4)RAD`.
FLUSH: `the_flush_margin_is_today_s_and_names_sr1337` (pins 1e-3 at Tol::DEFAULT and the written text of the pocket).
PREVIEW: `the_cut_preview_is_the_candidate_replay` (the preview volume while dragging is the closed form; the document
untouched until Enter; the timing printed: replay + tessellate + render 800 x 600, dev profile).
HEAP: tests/heap.rs's one test re-measured with the cut plate's pull preview at 800 x 600 (a pin added as SR1340 did).
Existing: every vugface_core test (37 at 102fff888) and vug-view test (144) unchanged by name and count (the declared
PLATE_ROWS line and the G1 adaptation the only content changes), the cube PNG sha256 ca3c101e...fa1b2 equal.
Go-red, one per table (PULL, OVERRIDE, REFUSE, TREE, EDGE-REF, SAVE, ANGLE, FLUSH, PREVIEW, HEAP, doc_core bool.rs,
no_std), each logged to a .txt, the file restored byte-identical (sha256 before / after).
Gates: `cargo check -p vugface_core --no-default-features` rc 0 (go-red: a `use std` in cut.rs); `./arroyo gates`
before the commit (25 gates; deps the known red); ledger-check RED count before and after, the row adding none.

## What the next arc in lane F needs from this one

`cut::touch` / `PullOp` / `Combine` (a revolve tool combines the same way: `try_record_combined` takes the feature it
closes with), `flush_margin` (the ONE line SR1337 flips), `Journal::save_text` (F2's UnaOS face writes the same text),
`bare` seeing every wrapper. Owed after this arc: VUG-FACE-OPEN-CORE (the open half), VUG-FACE-REVOLVE-COMBINE.

## BASELINE

`cargo test --offline --locked --no-fail-fast -p geom_core -p sketch_core -p mesh_core -p brep_core -p make_core -p doc_core
-p palette_core -p vugface_core -p vug-view` (CARGO_TARGET_DIR tgt-vugF, default threads, load < 6 and >= 6000 MB free
before the run; log base.log, EXIT read from the log): EXIT 0, 509 passed / 0 failed / 0 ignored over 61 result lines.
Per crate: brep_core 73, doc_core 117 (bool 15, diff 10, doc 24, from_sketch 4, intent 14, intent_scan 25, names 12,
param 13), geom_core 38, make_core 50, mesh_core 30, palette_core 0, sketch_core 20, vug-view 144 (deviation 43,
fillet 9, journal 22, photo 46, sketch 12, view 12), vugface_core 37 (bodies 14, face 14, heap 1, leaves 8). The 509
passing names saved (base-names.txt). ledger-check RED count: measured before the first edit.

## MEASURE (the seat's reply, built as ruled for commit 1 of 2)

MEASURE: PASS — one decision fn (cut::touch) on brep_core's own classifier, the preview and the commit are doc_core's replay of the candidate document (measured faster than today's preview), every edit through apply -> adopt, the edge tool and the save on SR1339's calls.
Rulings: D1 CHANGED: no flush margin at all (SR1337 landed; a face-drawn combine writes its sketch ON the face and its exact depth, THROUGH exactly the far extent): `flush_margin` and the shifted plane are NOT built; the arc is two commits: COMMIT 1 (this one, on 102fff888) everything that needs no flush boolean; COMMIT 2 (after the seat's fold tip) the pull wiring and its PULL / OVERRIDE / REFUSE / TREE / PREVIEW / HEAP tables with exact lengths. D2 APPROVED. D3 APPROVED. G1 GRANTED (vessels/vug-view/tests/fillet.rs).
Conditions 1 (the rule as text, a test each, the body behind), 2 (any rigid frame), 3 (through snap: deeper and within tol.lin), 5 (undo after a save, a second save byte-identical) are commit 1's tests; 4 (the refusal at the pull) is commit 2's; 6 the host line count is in the hand-back.

## Built departure (stated, measured)

A committed pull now draws the document's replay (`Journal::restore` in sketch.rs `commit_pull`), not the pull's preview: the
preview's Brep carries the face's sketch-slot ids as sources, so `edge_word` spelled a word naming another entity and the
host's SR518 fillet test (G1) replayed `SourceGone("swept extrude e2")` (run1.log). The body is the same geometry, now with
the document's restamped sources; every existing test unchanged.
