vugshell DESIGN (SR1551 SHELL + SR1554 VOLMESH-THIN-FILLET), cut 902dff798, tree clean, no product code yet.
Records: scratch vugshell/probe/ (an instrumented COPY of volmesh_core + a harness, release, this box; copied into
docs/dev/evidence/wave36-seat/vugshell/ with the first commit, never product).

ALIGN:
(a) CODEX §2 Vug (3D) "CAD viewing, editing, and CAM/Slicing"; Peter: "the core of the CAD software to make models and
    don't forget to add materials analysis so that designs can be tested in software". Seam: shared-core.
(b) BP-shape-2 / BP-handlers-4 / R104 / BP-vug-4: the shell is ONE no_std core fn, brep_core `shell` (new src/shell.rs);
    its document word is doc_core's (replay), its screen command vugface_core's (src/shell.rs, the fillet tool's shape).
    Callers: vessels/vug-view (host face) -> vugface_core -> doc_core -> brep_core; unaos/crates/user-vug (UnaOS face)
    links una-abi only at this cut, so it gets the same core the day it links vugface_core; nothing face-only is built.
    The thin-fillet cure is volmesh_core general.rs only. Outside the cores: tests, frames, docs.
(c) Kept, checked against the planned diff: BP-vug-1 (f64), BP-vug-2 (every comparison takes the caller's Tol; the narrow
    check's band is the tessellation chord it states, not an epsilon), BP-vug-4 (pure), BP-vug-6 (the shelled body writes
    STEP through step_core unchanged), BP-vug-3/-5/-7 untouched, BP-shape-2, BP-handlers-4. vug.md §5 in place: owed
    SHELL -> SHELL BUILT by SR1552 (+ the screen word SR1553); VOLMESH-THIN-FILLET re-written with this measure, BUILT by
    SR1555 once ruled. Sheet stays 52 lines.
(d) LAWS §3 (one arc, blueprint gate, one ledger row per commit), §4 (design before code), §5 (go-red by mutation, pins
    named old -> new, byte identity measured).

SR1551 SHELL — vugthin's measure checked against the code at 902dff798: CONFIRMED, two corrections.
- Correct: a boolean cannot do it (bool.rs refuses torus pairs; SR1524's chain blends are tori). The offset is closed form
  per kind; surfaces.rs has every kind's frame, normal and distance; validate.rs is the judge.
- Correction 1: the vertex rule. A vertex's offset is NOT "the three planes": at a tangent junction (a box side running
  into its R5 corner cylinder, a chain blend into its wall) two faces share a normal. Rule: d solves n_i . d = -t_i over
  the DISTINCT outward normals of the faces at the vertex (the minimum-norm solution in their span; 1, 2 or 3 normals),
  then is checked against every face (|n_i . d + t_i| <= Tol.lin) else refused by name. t_i = t, and 0 on the open face
  (that is what keeps the inner walls running up to the open plane: no special case for the rim). An edge interior point
  uses the same rule over its two faces.
- Correction 2: "a feature narrower than 2t" is NOT caught by closed form alone. A collapsing edge is (a rib's top: the
  inner line's length (v1'-v0').dir <= Tol.lin; a circle's radius <= Tol.lin), but a 3 mm wall between a pocket and the
  outside offsets into two crossing loops on one plane with no edge reversed, and the validator does not test loop
  crossings. So a sampled check, stated: every node of the inner faces' tessellation (brep_core `tessellate`, chord t/8)
  against the outer faces' triangles that share no vertex with its own face, the open face left out (geom_core
  `closest_point_triangle`, each face's box first): a gap under t refuses ShellNarrow naming both faces and the gap.

WHAT IT BUILDS: brep_core `pub fn shell(b: &Brep, open: Id, t: f64, tol: Tol) -> Result<Brep, Refusal>`, src/shell.rs
(~550 lines, one module): a new arena: every vertex, edge and face copied (outer, sources and Names kept, the open face
gains one inner loop: the rim), and an inner copy of every vertex and edge, and of every face but the open one:
plane moved -t along its outward normal (frame flipped so z stays outward, reversed false: extrude's convention);
cylinder r -/+ t (convex: material inside, r - t; concave r + t), torus minor -/+ t, same frame, same u; reversed flipped;
uv: u kept, a cylinder's v from its inner edges; a line edge from its two inner vertices (direction kept); a circle edge
same frame and t-range, centre moved along its axis, radius from the inner point at t0. Inner loops run reversed
(co-edges in reverse order, senses flipped). One shell, one solid; genus kept (V-E+F-R: 2(V-E+F-R) - 2 for a genus-0
body = 2). Then `validate` (a result that does not validate is refused with the validator's own refusal) and the narrow
check.
THE SET it takes: plane, cylinder and torus faces with line and circle edges: the box, the rounded box (R5 corners), the
SR1524 rounded block with its chain-filleted base (convex blends, r > t), a cylinder, a box with a round or square pocket
or a round boss (boolean results; `also` copied), the open face any PLANAR face with one loop.
REFUSES by name (new brep_core Refusal variants, Copy, Debug-printed by doc_core's Fault::Brep like every other):
- ShellBlend { face, r, t }: a convex cylinder or torus with r (its minor) <= t (the inner wall closes);
- ShellNarrow { a, b, gap, t }: a feature narrower than 2t (an inner edge collapses: a = b = the face; or the sampled gap);
- ShellFace { face, kind }: a cone or sphere face; Unsupported("shell of an ellipse or NURBS edge") for those curves;
- ShellOpen { face, why }: the open face "not planar", "has a hole", "tangent to a neighbour" (the vertex rule's check
  fails there: same normal, offsets 0 and t), "not a face of the body"; t <= Tol.lin or not finite: BadParam("shell t").
NAMES (src/names.rs, appended last like Instance / Mirror): `Source::Inner { of }`, word `[inner <src>]`. Every outer
face keeps its src, so every word written before the shell still names its face; `lineage` (face_matches' index-word
rule) leaves `[inner ..]` out, so an index word names the outer face. Edge and vertex words follow from the faces. One
arm each in volmesh_core lib.rs `source_heap` and doc_core replay.rs `entity_of` (exhaustive matches).

CLOSED CHECKS (brep_core tests/shell.rs; each body's inner volume written by hand):
1. box 40x30x20 t 2 open top: V = 24000 - 36*26*18; rounded box 80x50x30 R5 t 2: V = A(80,50,5)*30 - A(76,46,3)*28,
   A = wd - (4 - pi) R^2 (prisms); cylinder r 10 h 20 t 2: pi (100*20 - 64*18); box with a round pocket r 5 depth 5,
   open bottom: inner = 36x26x18 minus the r 7 pocket from z 13; box with a boss r 5 h 10, open bottom: inner = 36x26x18
   plus r 3 to z 28; SR1524's rounded block, base chain r 2, t 1: inner by Pappus (A' = r'^2 (1 - pi/4), the straight
   lengths plus 2 pi (R' - d'), d' = r'(10 - 3pi)/(3(4 - pi)), r' = 1, R' = 4). Each: rel <= 1e-12 (to rounding),
   validate Ok, genus 0, face count 2F - 1.
2. THE SR1520 HAND-DRAWN ENCLOSURE: doc_core tests/shell.rs replays sr1520's box (80x50x30 R5) then `shell t=2 open=<top>`
   against the hand-drawn `box` minus `pk` (the 28-deep R3 pocket): volumes compared bit for bit, or the last-bit
   difference measured and explained (different face sets summed in a different order); then both with the lip joined.
3. STEP: step_core tests/shell.rs writes and reads the shelled rounded box: volume bit for bit (step_core joins the
   touched set: its suite runs at the end, not --no-run; it holds the STEP code).
4. MESH AND STUDY through SR1539/SR1542: doc_core tests/shell.rs, a shelled 40x30x15 box t 2 studied at h 4 in dev (the
   forecast words first, under 60 s); #[ignore] release: the shelled enclosure (80x50x30, t 2, lip joined) studied at h 2.3,
   its forecast, T10, peak and factor of safety pinned in evidence beside SR1542's hand-drawn figures.
Refusal tests: R5 box t 5 -> ShellBlend; a 3 mm rib t 2 -> ShellNarrow (collapsed edge); a 3 mm wall between pocket and
outside t 2 -> ShellNarrow (sampled gap, both faces named); a revolved body with a sphere -> ShellFace; open = a cylinder
face -> ShellOpen "not planar"; a through hole in the open face -> ShellOpen "has a hole". Names: every outer face word
resolves to the same face before and after; an inner face's word is [inner ..]; an index word names the outer face.
GO-REDS (each alone, seen red, restored byte-identical): convex cylinder r + t (volume red); the open face offset t not 0
(EdgeOffSurface at the rim); the narrow check skipped (the pocket-wall test red); inner loops not reversed (CoEdgeSense).

THE DOCUMENT WORD (doc_core): `shell <id> on=<feature> t=<mm> open=<face word>`: Stmt::Shell { id, on, t, open: String },
the face word stored as text and read by the study's road (lex `face_word`; replay `study_face`: read_word + resolve_face
+ name_fault, so a gone or ambiguous face is the same Fault the study gives); replay in `edit_step` beside fillet (on's
solid, Upstream, Fault::Brep), `stand` stands it in its body; write, diff, refs, id arms. A feature itself, so a later
fillet or study stands on it. The over-cap files split first, PURE MOVE (no line changed but `pub(crate)`):
replay.rs 1,538 -> the study section (`studies` .. `fea_load`, ~220 lines) to src/replay_study.rs; lex.rs 1,569 -> the
edge-word section (~185 lines) to src/lex_words.rs; the moved multiset and the suite printed identical before and after.
THE SCREEN (vugface_core src/shell.rs, the fillet tool's shape, no host type): `w` (wall) opens Shell at the face under
the cursor (View::hit -> Body::face_of), a click re-picks, t typed through sketch.rs `type_into`, Enter runs brep_core
`shell` on the Body's Brep and re-tessellates; a refusal is shown at the face by its name ("ShellBlend r 5 <= t 5",
"ShellNarrow 1.000 mm between [..] and [..]", "ShellOpen not planar"), the body unchanged, the tool open; Esc cancels.
The commit writes `shell s<n> on=<feature> t= open=[<word>]` through journal `record_edit` (one more arm). View gains
`shell: Option<ShellTool>`, its key / press / overlay calls folded onto the fillet tool's three lines; help.rs one row.
Frames (vug-view tests/shell_frames.rs, headless): the box; shelled t 2 open top; a refusal; the shelled enclosure's
forecast and its study. for-peter.md in plain words.

SR1554 VOLMESH-THIN-FILLET — MEASURED (probe/: m-encl*.txt, L80.*, m-Lsweep.txt; release)
- Reproduced: the SR1524 floor-filleted enclosure at h 4 quarter 2: ElementInverted after 307.0 s (32 rounds; 3..30
  elements inverted after untangle in each "inverted" round; 179 records).
- WHICH ELEMENTS: all 179 on the concave r 1 fillet's CYLINDER faces (none on its tori), z 2..3. Every one is valid
  straight-sided (straight-T10 score 1.000, linear dihedral 9.4..42 degrees): the MID NODES ON THE FILLET invert it, not
  the straight tet. 143 of 179 have NO interior vertex: a flap, four corners on the fillet, two of its faces that face's
  surface triangles, closed by one interior chord, least height 0.03..0.33 mm; sagitta / height 0.23..0.89. `untangle`
  moves only interior vertices, so it cannot touch them; `peel` takes exactly this shape but only under 10 degrees.
  Each takes 50..95 % of its curvature displacement with det J > 0 (amax 0.50..0.95).
- SMALLEST BODY: an L section (floor and wall 2 mm, its inner corner r 1) 80 mm long at h 4 quarter 2: ElementInverted
  after 33.0 s, the same class (29 of 35 no interior vertex, all on the fillet cylinder, amax >= 0.4). 20 mm long it
  meshes; with g 3 it restarts on inversion 7 rounds running (1.5 s): the dev test, with a round cap of 4.
- r/h: quarter 2 puts 0.79 r edges on r 1; the flaps are caps of those edges. A per-face size on the concave fillet faces:
  1.0 r = today (fails); 0.75 r meshes in 28 rounds 305 s; 0.5 r in 4 rounds 38.5 s, 176,431 T10; 0.35 r TooLarge
  2,459,787 by the estimate.
- CURES, each in the copy, the enclosure / the L-80:
  | cure | enclosure h 4 q 2 | L-80 |
  | today | ElementInverted 307 s | ElementInverted 33 s |
  | size 0.5 r on concave fillet faces | 4 rounds 38.5 s 176,431 T10, nodes on the surface | 3 rounds 3.3 s 44,404 |
  | peel's gate widened: a flap whose curved T10 is inverted | 9 left (one interior vertex each), then NotConforming at the lip, 95.5 s | 10 rounds 7.8 s 29,528, on the surface |
  | relax: an inverted element's curved mid nodes back toward the chord by the least fraction with det J > 0 | 15 rounds 123 s 132,682, 0.023 mm off the surface | 10 rounds 7.3 s 29,534, 0.0094 mm |
  | peel, then relax for what peel leaves | 9 rounds 60.3 s 131,558 T10 (13 peeled, 6 mid nodes relaxed, 0.023 mm = 2.3 % of r), volume rel 2.5e-6 | 10 rounds 7.8 s (peel alone) |
RECOMMEND: peel then relax, in volmesh_core general.rs, extending the two existing steps, no new mesher: (1) `peel`
also takes a flap (four corners on one curved face, two faces its surface triangles) whose T10 with its mid nodes on the
surface is inverted, at any dihedral: exact, every node stays ON the surface; (2) after untangle, an element still
inverted has its CURVED mid nodes moved toward their chords by the least fraction (in 1/40 steps) with det J > 0 at the
check's points, every element sharing a moved node re-checked to a fixed point; a node may go at most the whole sagitta
(it then is the chord: the straight element is valid in every case measured); the boundary check takes a moved node at
its stated distance; GeneralStats says "n mid nodes moved off the surface, at most x mm" and doc_core says it in the
study's words; nothing moves on a body that never inverted (the eleven digests re-measured, each move named old -> new
with its answer). Not taken: size 0.5 r alone (34 % more elements on the enclosure, 50 % on the L, and the threshold is
measured on one radius); refusal up front (the forecast already says the cost; a cure that meshes is better than a
refusal). Owed beside it, measured not cured: the lip's protection walk (peel-only run ended NotConforming at the lip).

COMMIT ORDER (each: gates, ledger-check RED 2962 before and after, metadata, blueprint-check 0, oneface new 0):
1 SR1551 doc_core split (pure move) + this design and the probe records in evidence.
2 SR1552 brep_core shell + Source::Inner (+ the two match arms) + doc_core Stmt::Shell + tests (brep_core, doc_core,
  step_core) + vug.md SHELL row.
3 SR1553 vugface_core shell tool + help row + vug-view frames + for-peter.md.
4 SR1554 the THIN-FILLET measure recorded (evidence + vug.md row re-written), no product code.
5 SR1555 what the seat rules, then the whole suites.
Files: brep_core src/{shell.rs new, lib.rs, names.rs}, tests/shell.rs; doc_core src/{lib.rs, lex.rs, lex_words.rs new,
replay.rs, replay_study.rs new, write.rs, diff.rs}, tests/shell.rs, tests/names.rs (one arm); volmesh_core src/lib.rs
(one arm) [+ general.rs for SR1555]; step_core tests/shell.rs; vugface_core src/{shell.rs new, lib.rs, view.rs, help.rs,
journal/edit.rs}; vessels/vug-view tests/shell_frames.rs; docs: LEDGER.md rows, vug.md §5 in place, evidence vugshell/.
