# VUGNAMES (SR1331, plan arc M2 BREP-NAMES, decision RD-2) — design

ALIGN:
(a) CODEX handler: Vug (docs/CODEX.md:45, 3D, "CAD viewing, editing, and CAM/Slicing"); VUG.md §3 principle 3 ("The
    feature tree must not break ... references geometry by stable semantic ids, and a reference that cannot be
    re-resolved says so by name"). Seam: shared-core. This arc builds no face behaviour and no document behaviour.
(b) ONE core: `unaos/libs/cad/brep_core` (no_std + alloc, forbid(unsafe_code); geom_core / sketch_core / mesh_core by
    path; Cargo.toml unchanged, no new crate, no new dependency, Cargo.lock untouched). No private stand-in of anything
    another cad core owns: the source of a swept face IS sketch_core's own `EntityId` (already re-exported by
    brep_core, `lib.rs:68`), carried from sketch_core's `Profile` `Edge::src` (`sketch_core/src/profile.rs:21-26,45`).
    The two faces reach it only through cores:
    - host `vessels/vug-view` (links brep_core today, `vessels/vug-view/Cargo.toml:21`; after F1 through vugface_core);
    - UnaOS `unaos/crates/user-vug` (links no CAD core at this cut, plan 1.0; F2 links vugface_core -> doc_core ->
      brep_core).
    The fns each face will call (through doc_core D2 replay and vugface_core F1/F2; NOT in this arc):
    `Brep::edge_ref` (the edge tool's pick becomes a reference, today `vessels/vug-view/src/fillet.rs:112` copies
    `ed.name`), `Ref::to_word_with` / `Ref::from_word_with` (the document writes / reads the reference, the entity
    spelled by its text id through doc_core's `name_of` / `ents`, `doc_core/src/replay.rs:113-122`), `Brep::resolve_edge`
    (replay resolves a fillet / chamfer edge, today `doc_core/src/replay.rs:384` `edges_named`), `Brep::face_ref` /
    `Brep::resolve_face` (sketch-on-face D2, supports and loads D4 / F4). What each face will show, identically (same
    core): after an upstream sketch edit that inserts or reorders segments, the same fillet regenerates on the same edge;
    a reference whose source is gone is the refusal by name at the feature (`SourceGone` with the source's words, e.g.
    `[swept extrude l3]`), never a fillet on a neighbour. Lines outside the core: NONE (no doc_core, vug-view, step_core,
    geom_core, sketch_core, kernel or unaos/crates file).
(c) Rows kept, each checked against this diff:
    - BP-shape-2 (shape.md:14): the capability is in the one core both faces link (brep_core); no face code.
    - BP-handlers-4 (handlers.md:16): no host-only code; nothing under vessels/, handlers/, tools/.
    - BP-vug-1 (vug.md:12): no geometry type is added or changed; no f32 anywhere in the diff (naming is combinatorial).
    - BP-vug-2 (vug.md:13): no epsilon of the core's own: references are compared by equality of sources, never by a
      distance; the only `Tol` in the diff is the existing callers' (extrude / revolve / fillet / boolean unchanged).
    - BP-vug-4 (vug.md:15): pure fns (a value in, a value or a named refusal out), no I/O, no clock, no global state,
      `alloc` only (Box / Vec / String); no panic path (a malformed word is `WordRefusal`, an unresolvable reference
      `NameRefusal`, a walk that cannot close `NameRefusal::NotManifold`).
    - BP-vug-6 (vug.md:17): the reference's word form is plain text in the document's own lexical shape (bracketed lists
      of words: doc_core's lexer, `doc_core/src/lex.rs:53`, reads it with its existing `list`), so the native document
      stays a text a diff can read.
    - BP-vug-3, -5, -7: not touched (no make_core, scan or Vein code).
    - BP-shape-4 (subsystem names only), BP-shape-10 (no new dependency): kept.
    - Blueprint invariant NEW: yes, one: "a brep reference survives an upstream edit: a face carries its SOURCE, an edge /
      vertex is named by the faces that bound it, and a reference that does not resolve refuses by name". It goes into
      vug.md as ONE exact-substring replacement on the VUG-BREP-1 row (the row whose owed list names VUG-BREP-NAMES):
      `VUG-BREP-NAMES (sketch EntityId into \`Name\`)` -> `VUG-BREP-NAMES BUILT by SR1331 (<one-paragraph body>)`,
      quoted in the commit body. No new row (the §5 grammar: a row is edited in place; the sheet is 52 lines).
(d) LAWS: §3 (one arc, the blueprint front gate, commit on the executor branch, never stash / push / rewrite), §4 (the
    executor builds and proves its own fixture, no battery), §5 (verification by execution: every claim a host test,
    go-red by mutation, `cmd > log; echo rc`, no pipe on a verdict, counts with their sha), §8 R131 (this design before
    the cut).

## 1. Measured at the cut (1094b8238, worktree clean)

Name today: `pub struct Name { pub op: OpKind, pub role: Role, pub a: u32, pub b: u32 }` (`brep_core/src/topo.rs:62-68`,
Copy, PartialEq, Eq; no Hash / Ord), held on `Vertex::name` / `Edge::name` / `Face::name` (`topo.rs:73,81,116`), stamped by
`Brep::add_vertex` / `add_edge` / `add_face` (`topo.rs:166-204`). For extrude / revolve `a` = profile LOOP index and `b`
= SEGMENT index (`build.rs:167-169` `nm`), so an inserted or rotated segment renames every side face, sweep edge and
cap edge after it.

### 1.1 Every place a Name is minted in brep_core
| file:line | op | what | a / b today |
|---|---|---|---|
| build.rs:219, :223 | Extrude | cap vertices | loop, segment |
| build.rs:234, :242 | Extrude | cap edges | loop, segment |
| build.rs:250 | Extrude | sweep edges | loop, segment |
| build.rs:259, :262 | Extrude | the two cap faces | 0, 0 (no index) |
| build.rs:283 | Extrude | side faces | loop, segment |
| build.rs:434, :444 | Revolve | vertices at angle 0 / the end angle | loop, segment of the MERIDIAN loops (reversed when the map reflects, `build.rs:397-399`) |
| build.rs:465, :476 | Revolve | profile edges (seam when full, else cap) | loop, segment |
| build.rs:491 | Revolve | sweep circles | loop, segment |
| build.rs:511, :524 | Revolve | the two cap faces (partial) | 0, 0 |
| build.rs:609 | Revolve | side faces | loop, segment |
| primitives.rs:31-41 (box_, cylinder, cone, sphere, torus) | via `extrude_loops` / `revolve_loops` | as above | no `Profile`, so no sketch entity exists |
| bool.rs:115-116 `section_name`, used :443 (pierce vertex), :497-504 (section vertices / edges) | Boolean | Section | the two operand Ids (per-operand, collide across operands, bool.rs:26) |
| bool.rs:427, :521 | (kept) | operand vertices / edge pieces keep their Name | — |
| bool.rs:628-629 | (kept) | a kept sub-face keeps its operand face's Name; BOTH operands' faces can carry the same Name | — |
| fillet.rs:554-642 (`build`, per plan), :846 (`corner_vertex`), :884 (`corner_patches`), :1155-1205 (`ring_build`) | Fillet / Chamfer | Blend / Trim | a = the source edge's (or corner vertex's) Id |
| step_core/src/read.rs:691 (outside this arc) | Import | Entity | instance number, solid index |

### 1.2 Every consumer that resolves or spells a Name, and whether the index form reaches a saved .vug
| consumer | what it does | in a saved .vug? |
|---|---|---|
| brep_core `Brep::edges_named` topo.rs:259, `faces_named` bool.rs:70 | exact-Name match | — |
| doc_core lex.rs:949-967 `edge_names` | reads `edges=[[op role a b] ...]` as four words into a `Name` struct literal (:960) | YES: the ONLY place. `fillet <id> on=<f> edges=[[extrude sweep 0 1]] r=` / `chamfer ... d1= d2=` (lib.rs:217-222) |
| doc_core write.rs:548 `write_edit`, lib.rs:451 `name_words`, lib.rs:429-447 `OP_KINDS` / `ROLES` | writes the four words | YES (same statements) |
| doc_core replay.rs:384 (`edges_named`, 1 / 0 `NoSuchEdge` / >1 `AmbiguousEdge`), :485 `unique_edges` | resolves on the `on` solid | — (faults carry the four words) |
| vug-view src/fillet.rs:112, :263 | the edge tool copies `ed.name` into the statement | via doc_core's writer |
| vug-view tests journal.rs:873, :933; doc_core tests doc.rs:505, :531; brep_core tests primitives.rs:177-179, fillet.rs:83, :230 | build `Name { op, role, a, b }` struct literals | — |
| scan_core src/deviation.rs:411 `face_name` | `<solid>/<op>.<role>.<a>.<b>:<kind>` text in the deviation / GD&T report | no (a report, not the document) |
| step_core | mints Import names (read.rs:691, a struct literal); write.rs reads no Name | no |
| volmesh_core | not in this tree (another arc in flight) | — |

Consequence that shapes the design: `Name` is built by STRUCT LITERAL in doc_core (lex.rs:960), step_core (read.rs:691)
and the vug-view / doc_core tests. Adding a field to `Name` breaks the compile of crates this arc may not edit, and Rust
has no stable default field values. So `Name` keeps exactly its four public fields and stays `Copy`; the source rides
BESIDE it.

sketch_core facts: `EntityId(pub u32)` is a slot, never reused (removal leaves a tombstone, `entity.rs:28-31,281`);
every `Profile` edge carries `src: EntityId` (`profile.rs:21-26`). doc_core replays entities in document order so the
replayed `EntityId(n)` is the n-th live statement, and maps text id <-> EntityId (`replay.rs:113-122` `ents`,
`name_of`); D2 spells the source by text id through that map, so a document edit that renumbers EntityIds does not move
a written reference.

Suites at the cut (this worktree, before any edit): numbers in the hand-back from `baseline.log` (the plan measured
381 / 0 for the ten cad crates, 144 / 0 vug-view). `./arroyo gates`: `GATES: 25 run 24 green -> FAIL`, red row `deps`
(`deps-audit --check (policy any): 90 crates, 25 failing`), known red at this base. ledger-check: `GATE-LEDGER: RED —
2960 finding(s)`.

## 2. The mechanism extended, and what is not duplicated

- Extended: the arena's generator naming (`topo.rs` `Name`, `add_face`, `edges_named` / `faces_named`'s exact-match
  rule) and the one profile adapter (`build.rs:98` `loops_of`, "nothing else in the crate reads sketch_core's shape").
  The sources are read from the `Profile` by that same adapter, never by a second reader.
- NOT duplicated: sketch_core's EntityId (used as is, no brep id type for it); doc_core's text-id map (the codec takes a
  closure for the entity word, it keeps no names); `edges_named` / `faces_named` (kept, and the legacy branch of the new
  resolvers is that same exact-Name rule); validate's co-edge pairing (the vertex walk assumes and checks it, it does
  not re-validate).
- One interim second copy, by the brief's order: brep_core gains the four-word spelling of a `Name` (`Name::to_word` /
  `from_word`, tables `OP_WORDS` / `ROLE_WORDS`) because doc_core (lib.rs:429-451) may not be edited in this arc. The
  spelling is byte-identical to doc_core's (a pinned test lists all 6 + 9 words copied from doc_core lib.rs:429-447);
  D2 deletes doc_core's tables and calls brep_core's (owed, named in the hand-back).
- Ids are not used in any reference (the cross-operand Id collision, bool.rs:26, stops mattering for references).

## 3. The shape

### 3.1 Data (new file `unaos/libs/cad/brep_core/src/names.rs`, CHARTER line, `pub mod names`, re-exported)
```rust
/// What a face was generated FROM (RD-2): the intent its Name's indices stand in for. Faces store it; edges and
/// vertices are named by the faces that meet there.
pub enum Source {                                   // Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash
    Name(Name),                                     // no source given: today's generator Name, matched exactly
    Swept { op: OpKind, entity: EntityId },         // extrude / revolve side face: the profile segment's sketch entity
    Operand { k: u8, of: Box<Source> },             // kept from boolean operand k (0 = first argument): its own source
    Blend { op: OpKind, edge: Box<EdgeRef> },       // fillet / chamfer face: the edge it replaced = its two faces
    Corner { op: OpKind, vertex: Box<VertexRef> },  // a corner patch: the vertex it replaced
}
pub struct EdgeRef { pub faces: [Source; 2], pub ends: Option<[VertexRef; 2]> }  // faces sorted; ends sorted, only
                                                                                 // when the face pair alone is shared
pub struct VertexRef { pub ring: Vec<Source> }      // the faces around the vertex in the walk order, rotated to the
                                                    // least rotation (intrinsic to the oriented shell)
pub enum Ref { Name(Name), Face(Source), Edge(EdgeRef), Vertex(VertexRef) }
pub enum RefKind { Vertex, Edge, Face }
pub enum NameRefusal {
    SourceGone { src: Source },                     // a source the reference names is on no face of this body
    NoSuch { kind: RefKind },                       // the sources exist but do not meet as named
    Ambiguous { kind: RefKind, count: u32 },        // more than one entity carries it (never a pick)
    WrongKind { want: RefKind, got: RefKind },
    NotManifold { vertex: Id },                     // the walk around a vertex does not close (an invalid shell)
}
pub struct WordRefusal { pub at: usize, pub what: &'static str }   // byte offset + the named reason
pub const OP_WORDS: [(&str, OpKind); 6];  pub const ROLE_WORDS: [(&str, Role); 9];  // doc_core's spellings
```
`Face` gains `pub src: Source` (topo.rs:114). `Name`, `OpKind`, `Role` gain `Hash, PartialOrd, Ord` derives (additive).
`Vertex`, `Edge`, `Name` fields unchanged. Why the cap faces carry `Source::Name`: a cap's Name holds no index (a = b =
0, build.rs:259/262/511/524) so it is already stable; "which sketch" is the document feature (`on=`), which D2 spells.

### 3.2 Who stamps what
- `Brep::add_face` (unchanged signature) sets `src = Source::Name(name)`: every old constructor path (primitives,
  step_core's reader, any hand-built arena) produces exactly today's Names and a source equal to its Name.
- build.rs: `loops_of` returns the segment loops AND the parallel per-segment `EntityId`s (the one adapter);
  `extrude_loops` / `revolve_loops` take `srcs: Option<&[Vec<EntityId>]>`, reversed / reflected in step with the loops
  (build.rs:198-208 extrude below the plane, :396-399 the meridian reflection); each side face gets `Source::Swept { op,
  entity }`. primitives.rs passes `None` (Source::Name, as today). Every Name stays the value it is today.
- bool.rs:628-629: the emitted face's `src = Source::Operand { k: s.k as u8, of: Box::new(operand face's src) }`; its
  Name unchanged.
- fillet.rs `build`: the sources of the new faces are computed on the INPUT `b` before the clone is edited (plans:
  `b`'s EdgeRef of `p.e`; corners: `b`'s VertexRef of the patch vertex; rings: `b`'s EdgeRef of `g.e`), in the order the
  `blends` list is pushed, and assigned to `w.faces[bf].src` before the compaction (`fillet.rs:677`); every untouched face
  keeps its src through the clone (as it keeps its Id and Name today). Names unchanged.

### 3.3 Fns (names.rs, `impl Brep` and the codec)
```rust
pub fn face_ref(&self, face: u32) -> Result<Ref, NameRefusal>;     // Ref::Name(n) for Source::Name(n), else Ref::Face
pub fn edge_ref(&self, edge: u32) -> Result<Ref, NameRefusal>;     // Ref::Edge: the two faces; ends only if shared
pub fn vertex_ref(&self, vertex: u32) -> Result<Ref, NameRefusal>; // Ref::Vertex: the ring
pub fn ref_of(&self, id: Id) -> Result<Ref, NameRefusal>;          // by Id (Brep::find), any kind
pub fn resolve_face(&self, r: &Ref) -> Result<u32, NameRefusal>;   // the slot, or the refusal by name
pub fn resolve_edge(&self, r: &Ref) -> Result<u32, NameRefusal>;
pub fn resolve_vertex(&self, r: &Ref) -> Result<u32, NameRefusal>;
impl Ref { pub fn to_word(&self) -> String; pub fn to_word_with(&self, ent: &dyn Fn(EntityId) -> String) -> String;
           pub fn from_word(s: &str) -> Result<Ref, WordRefusal>;
           pub fn from_word_with(s: &str, ent: &dyn Fn(&str) -> Option<EntityId>) -> Result<Ref, WordRefusal>; }
impl Name { pub fn to_word(&self) -> String /* "extrude cap_end 0 2", doc_core's name_words */;
            pub fn from_word(s: &str) -> Result<Name, WordRefusal>; }
```
- A reference is minted only if it resolves back to its own entity: `face_ref` refuses `Ambiguous` when another face
  carries the same source (a boolean that SPLIT a face into pieces: both keep their operand face's source; the fragment
  discriminator is owed, VUG-BREP-NAMES-SPLIT); `edge_ref` uses the face pair, adds the two end rings only when another
  edge has the same pair (a two-segment loop's two sweep edges), and refuses `Ambiguous` if even that is shared;
  `vertex_ref` refuses `Ambiguous` / `NotManifold` likewise.
- Resolution: `Ref::Name(n)` is TODAY's exact rule (the kind's entities whose Name == n: 1 -> it, 0 -> `NoSuch`, >1 ->
  `Ambiguous`), so an old reference resolves byte-for-byte as `edges_named` does. A source reference first checks that
  every source it names is on some face of the body (else `SourceGone { src }`, the first missing in sorted order — never
  the nearest survivor), then matches (`NoSuch` / `Ambiguous` by kind). A Ref of another kind is `WrongKind`.
- The vertex walk (the ring): from each co-edge ending at v, step to the next co-edge of its loop (leaving v), to that
  edge's other co-edge (ending at v again), reading each face's source; validate guarantees every edge two co-edges in
  opposite senses; a walk that does not visit every co-edge ending at v, or meets an edge without exactly two co-edges,
  is `NotManifold { vertex }`. No geometry, no Tol.

### 3.4 The word form (stable text; bracketed lists of words in doc_core's lexical shape, lex.rs:53)
```
ref    := name4 | src | edge | vertex          (a top-level four-word list is Ref::Name)
name4  := '[' op role a b ']'                  today's words exactly: [extrude sweep 0 1]
src    := name4 | '[' 'swept' op ENT ']' | '[' 'operand' k src ']' | '[' 'blend' op edge ']' | '[' 'corner' op vertex ']'
edge   := '[' 'edge' src src ']'  |  '[' 'edge' src src vertex vertex ']'
vertex := '[' 'vertex' src+ ']'
```
The first word after `[` decides the form (`swept`, `operand`, `blend`, `corner`, `edge`, `vertex` are not op words).
`ENT` is the entity's word: `to_word` writes the decimal EntityId; `to_word_with` / `from_word_with` take the caller's
spelling (D2: doc_core's text id). Separators are single spaces; the writer is byte-deterministic.

## 4. The compatibility rule (decided)

An old document's edge reference `[op role a b]` reads (in D2) as `Ref::Name(name)` and resolves by the exact-Name rule
it has today, so every document written today reads and replays to the same body. D2 UPGRADES it on the next write: the
writer replaces the four words with `edge_ref(resolved).to_word_with(text ids)`; the four-word form stays accepted with
no version bump (the SR652 precedent keeps version 1). In THIS arc doc_core is untouched, so every document reads,
replays and writes exactly as today: proved by the doc_core (and vug-view) suites with every test name and count
unchanged; and in brep_core by the fixture words of doc_core's CUBE document (`doc_core/tests/doc.rs:527`
`edges=[[extrude cap_end 0 0] [extrude sweep 0 1]]`) resolved on the same 10 mm cube built by `extrude` of the same
square profile: `Ref::from_word` gives `Ref::Name`, `resolve_edge` gives the same edge `edges_named` gives, `edge_ref` of
it is the source form, and that word resolves to the same edge (the upgrade round trip).

## 5. Tests (new file `unaos/libs/cad/brep_core/tests/names.rs`; the reference of each named in its comment)

1. `a_named_edge_survives_an_inserted_segment_and_a_rotated_loop`: a 40 x 20 rectangle profile A, B, C, D (sketch
   entities 10..13, built as a `Profile` with explicit `src`), extruded 10. References minted on build 1: edge (A, B),
   edge (C, D), edge (D, A), the cap-start edge of A, face A. Build 2: a segment E (entity 14) inserted before C (a
   chamfer of the B-C corner) and the loop rotated to start at E. Each reference resolves on build 2; asserted by the
   resolved edge's two end points against the closed-form corners read from the profile numbers ((40, 0, 0)-(40, 0, 10)
   etc.); the tolerance is measured, then pinned. The same with `revolve` by pi about a sketch axis whose map REFLECTS
   (axis_d = (0, -1), so build.rs:397-399 reverses the meridian loops): a rotation by pi sends (x, y, 0) to (-x, y, 0),
   the closed form of the sweep circle's end. `the_index_name_of_the_same_edge_moves_after_the_edit`: today's
   `Name { Extrude, Sweep, 0, 1 }` resolves (edges_named) to B's start corner on build 1 and to a different corner on
   build 2 (asserted different): the old scheme renames.
2. `every_reference_is_unique_and_resolves_to_itself`: extrude of a rectangle with a circular hole; full and partial
   revolve; `union` of two offset cubes built from the SAME profile (identical local sources); plate minus a through
   cylinder; one-edge fillet; all-twelve-edge fillet (the corner patches); the boss-top rim torus fillet; a chamfer. For
   every face, edge and vertex: the ref mints, all refs of a body are pairwise distinct, each resolves to its own slot.
   `two_operands_with_identical_local_sources_do_not_collide`: in the union, the operand faces' sources are equal
   pairwise and the result's carry `Operand { k: 0 }` / `{ k: 1 }`, distinct. `a_split_face_refuses_ambiguous_by_name`:
   a cube minus a through slab splits its side faces; `face_ref` is `Ambiguous { Face, 2 }`, never a pick.
3. `a_dimension_edit_keeps_every_reference`: length 10 -> 25 and width 40 -> 55 (topology unchanged): every face, edge
   and vertex ref, in slot order, identical; every Name identical.
4. `a_deleted_source_refuses_by_name`: C deleted and redrawn as entity 20: `resolve_edge` of edge (C, D) and
   `resolve_face` of face C are `SourceGone { src: Swept { Extrude, EntityId(12) } }`; edge (A, B) still resolves.
5. `words_round_trip_and_are_stable`: `from_word(to_word(r)) == r` for every ref minted in test 2's bodies, and with a
   caller's entity spelling (`l<n>`); pinned literals (e.g. `[edge [extrude cap_start 0 0] [swept extrude 10]]`,
   `[operand 1 [extrude side 0 2]]`, a blend and a corner word); the CUBE fixture words of §4 and the upgrade round
   trip; `Name::to_word` for all 6 op and 9 role words equals doc_core's (copied from lib.rs:429-447); named word refusals
   (unclosed `[`, unknown tag, bad number, operand index 2, trailing text, empty ring).
6. Guards: the whole suites of the ten cad crates, vug-view, doc_host, photo and scan with test names identical to the
   baseline apart from tests/names.rs; `cargo check -p brep_core --no-default-features` rc 0 with a go-red (an
   `extern crate std` inserted). Go-red by mutation, each logged to a .txt with the file restored byte-identical by
   sha256: (i) build.rs stamps `Source::Name` on side faces -> test 1 red; (ii) bool.rs operand index forced to 0 ->
   test 2 red; (iii) the `SourceGone` check skipped -> test 4 red; (iv) the writer drops a word -> test 5 red.

## 6. Files and the shape of each change

- `unaos/libs/cad/brep_core/src/names.rs` (new): §3.1, §3.3, §3.4.
- `unaos/libs/cad/brep_core/src/topo.rs`: `Face::src`; `add_face` stamps `Source::Name(name)`; derives on `OpKind`,
  `Role`, `Name`; the module doc's "VUG-BREP-NAMES owed" sentence (:9-10) becomes the built one.
- `unaos/libs/cad/brep_core/src/build.rs`: `loops_of` returns the sources beside the loops; `extrude_loops` /
  `revolve_loops` take `srcs` and stamp side faces; `extrude` / `revolve` pass them.
- `unaos/libs/cad/brep_core/src/primitives.rs`: pass `None` (two call lines).
- `unaos/libs/cad/brep_core/src/bool.rs`: the face emit sets `Operand`; the module doc's Names paragraph.
- `unaos/libs/cad/brep_core/src/fillet.rs`: the blend / corner / ring face sources from the input, assigned before the
  compaction; the module doc's Names paragraph.
- `unaos/libs/cad/brep_core/src/lib.rs`: `pub mod names;`, re-exports, one doc paragraph.
- `unaos/libs/cad/brep_core/tests/names.rs` (new): §5.
- `unaos/libs/cad/README.md`: the brep_core row gains the sources clause and SR1331.
- `docs/dev/LEDGER.md`: one SR1331 row at the end of the S table (7 cells, owner `rmbp (Vug)`, `fixed-unflown — ...`).
- `docs/dev/blueprint/vug.md`: the one exact-substring replacement of (c).
- `docs/dev/evidence/wave36-seat/vugnames/`: design.md, tests.txt, gored-*.txt, gates.txt, nostd.txt.
No Cargo.toml, Cargo.lock, doc_core, vug-view, step_core, geom_core, sketch_core, kernel or unaos/crates file.

## 7. What others must change (hand-back)

- volmesh_core (in flight): it copies whole `Name`s onto boundary triangles and matches op / role / a / b; those fields
  stay public and unchanged, so it compiles unchanged. For the source to ride along it takes `Brep::face_ref(face)`
  (a `Ref`) per boundary face instead of (or beside) `faces[f].name`, and resolves supports / loads with
  `Brep::resolve_face`; a swept face's ref is `[swept extrude <entity>]`, stable through an upstream edit.
- D2 (doc_core): `edges=` reads a `Ref` (`from_word_with` over `ents`), writes `edge_ref(..).to_word_with(name_of)`,
  maps `NameRefusal` onto replay faults (`NoSuchEdge` / `AmbiguousEdge` plus a new `SourceGone`), retires
  `OP_KINDS` / `ROLES` / `name_words` onto `OP_WORDS` / `ROLE_WORDS` / `Name::to_word`.
- step_core (VUG-STEP-NAMES): imported faces are `Source::Name(Import ..)`; a STEP round trip of a swept body loses its
  sources until step_core writes them.
- M4 (pattern / mirror): `Source` gains an instance variant (additive).
