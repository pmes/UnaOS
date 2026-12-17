# vugnext design (SR1520 + SR1521), as sent to the seat

Its records ("scratch vugnext/measure/") are copied to sr1520-measure/ beside this file. The seat's answer:
MEASURE: PASS — SR1522 MESH-QUADRIC, SR1523 EXPORT, SR1524 FILLET-CHAIN, SR1525 owed rows; multimaterial stays owed as
two later arcs with this measure (conditions in sr1522.md and the commit bodies).

vugnext DESIGN (SR1520 VUG-MODEL-GAP + SR1521 FEA-MULTIMATERIAL), cut fe42b7052, tree clean, no product code yet

ALIGN:
(a) CODEX §2 Vug (3D): "CAD viewing, editing, and CAM/Slicing"; Peter's ask: make models, and test designs in software.
(b) BP-shape-2 / BP-handlers-4 / R104 / BP-vug-4: every capability below is ONE no_std core under unaos/libs/cad
    (brep_core, volmesh_core, fea_core, doc_core, vugface_core's command layer); callers vessels/vug-view (host, links
    vugface_core + doc_core) and unaos/crates/user-vug (the UnaOS face; links no cad core at this cut, vug.md F2).
    Outside a core: only the face's file write of export bytes (vug-view: std::fs, a platform arm) and its key binding.
(c) Kept: BP-vug-1 (f64), BP-vug-2 (one Tol), BP-vug-3 (Make on the model; export is a file, not a machine stream),
    BP-vug-4 (pure), BP-vug-6 (STEP AP214 / STL by the cores' own writers: no middleman), BP-shape-2, BP-handlers-4.
    No BP row changes; built items get clauses in vug.md §1/§5 rows in place (sheet at 52 lines).
(d) LAWS §3 (one arc, blueprint gate, ledger), §4, §5 (go-red by mutation; exact pins; a check that can fire).

SR1520 MEASURED (not guessed): three parts typed as .vug, replayed by doc_core, rendered by vug-view headless, solved
by doc_core::solve_study, exported by step_core write->read and brep_core::tessellate. Records: scratch
vugnext/measure/{sr1520-replay.txt, sr1520-studies.txt, *.vug}.
PART 1 L BRACKET (60x50x40, t 5, two r3.3 bolt holes cut, inside corner fillet r 4): MODELS, exact. Volume
  20795.225735 = 21000 - 2 pi 3.3^2 5 + (16 - 4 pi) 40. Study at h 2.5: 59.19 MPa at the fillet root, 107 s dev
  (at h 4 refused MeshTooCoarse "h=2.591814 or quarter=<n> meshes it"). A counterbore = two cut extrudes: composes.
PART 2 ENCLOSURE (80x50x30 rounded r5, 2 mm wall, pocket a hand-drawn offset rounded-rect r3, lip ring joined):
  MODELS BY HAND, exact (21684.513141 / lip 725.97 mm3 = closed form). Stops:
  - inside floor round / outside base round of a rounded profile: "Brep(Unsupported("fillet end edge not a line"))"
    (straight edge meeting a tangent arc), "Brep(Unsupported("fillet of a partial circle edge"))" (the arc edge),
    whole 8-edge chain "Brep(CornerNotBlended { vertex: Id(67), reason: "partial" })".
  - study at h 2.3 (2 mm walls): "NotConforming: the mesh did not conform to the body within 32 rounds; last at
    (80.000, 30.926, 1.118)" after 471 s dev.
  - no shell / offset: the person draws the inner profile and its radius (r - t) themselves.
PART 3 STEPPED SHAFT (revolve r12 x 30 + r8 x 30): MODELS, exact (19603.538158, Pappus). End chamfer 1x1 and shoulder
  fillet r1 exact (19579.452615 / 19614.626409 = Pappus). Stops:
  - keyway, run-out or closed rectangular: "Brep(Unsupported("partial cut across a curved face"))"; rounded-end keyway
    and a radial cross hole: "Brep(NotClosedForm { a: Cylinder, b: Cylinder })". (A flat to a shoulder works, exact.)
  - STUDY: plain shaft solves (45.41 MPa, 60 s) but its peak is "singular InsideCorner 270 degrees" at the sharp
    shoulder; the fillet that cures it refuses "UnsupportedSurface: the face [blend fillet ...] is a Torus; the general
    mesher takes planes and cylinders"; the chamfer "... is a Cone ...". So no round edge, chamfered hole or filleted
    shoulder can be tested.
ALL PARTS: no part can LEAVE the program. vug-view links no step_core and calls no STL writer; Save writes .vug only.
  Yet step_core write->read returns the same volume to the last bit for all three (12,785 / 36,993 / 6,542 bytes) and
  each tessellates watertight (0 boundary loops; bracket Euler -2 = its two holes). Also: the face has no key for
  revolve / pattern / mirror (the document has them; typed text only).

THE RANKED CANDIDATES (what, core, exact check, cost, refuses, recommend):
1. MESH-QUADRIC (volmesh_core surface.rs + general.rs): cone faces unrolled like the cylinder (sector, an isometry);
   torus and sphere uv-rectangle patches meshed in uv with the metric, mid nodes ON the surface by Surface::point at
   the mid uv; check_edges normals and the size field's curvature source for the three kinds. Exact checks: mesh
   volume -> Pappus on the filleted / chamfered shaft (converging, rate pinned), watertight, every node on its
   surface to Tol; a free shaft heated dT: stress 0 to rounding and u = alpha dT (x - x0) exactly (isoparametric T10
   reproduces a linear field on curved elements); a thick sphere under pressure vs Lame (revolved arc annulus). Then
   the shaft above studies with its fillet and its peak is no longer singular. Refuses: NURBS faces, a patch past a
   quarter turn of distortion (named), unchanged refusals elsewhere; every plane/cylinder mesh bit-identical
   (pinned). Cost: medium (~500 lines in volmesh_core, its tests). RECOMMEND: YES, FIRST (without it the fillet and
   chamfer the modeller already makes cannot be tested).
2. EXPORT STEP / STL (vugface_core command layer -> step_core::write / brep_core::tessellate + mesh_core stl
   write_binary; vug-view writes the bytes): `export <path>.step|.stl` on the face's : line and a key; the chord
   stated in the STL's words. Exact checks: write -> read volume bit-equal (the three parts), STL watertight with
   Euler = 2 - 2 genus, refusal named for an empty / held body. Refuses: a document with no body, a held body (names
   the statement), formats not written (3MF exists in mesh_core: offered too if the seat wants). Cost: small (~150
   lines, one dep vugface_core -> step_core). RECOMMEND: YES (the cheapest answer to "a part can leave").
3. FILLET-CHAIN (brep_core fillet.rs, split first: 1,239 lines): fillet / chamfer a tangent chain of line and arc
   edges between a plane and the swept walls of a rounded profile (the pocket floor, the base, a boss rim): the
   straight runs as today's cylinder blends, each arc as a torus patch (partial SR519 torus), joined at the tangent
   points on one shared meridian arc. Exact checks: volume of the rounded-rect pocket with floor fillet r =
   prism parts r^2 (1 - pi/4) L + Pappus on each quarter; validate; tessellation watertight; with 1 the mesher and a
   study run on it. Refuses: a chain that is not G1 at a vertex (names the vertex and angle), radius past the
   smallest arc / wall (RadiusTooLarge in closed form), non-planar floor. Cost: medium-large. RECOMMEND: YES after 1.
Weighed, NOT recommended now:
4. CUT INTO A CURVED FACE (keyway, cross hole): rectangular keyway = a cylinder face with a rectilinear uv loop
   (generator lines and arcs: closed form) through bool/mass/tess/classify/volmesh/step: large; the round-end keyway
   and cross hole need cylinder/cylinder curves (not closed form: NURBS fit with a stated error): larger. Owed as
   VUG-BREP-SSI's first step; next arc after 1-3.
5. SHELL: the hand road above is exact today; an inward offset changes topology at fillets r < t; and a 2 mm wall
   does not mesh (NotConforming) - a shell is untestable until the mesher handles thin walls (owed VOLMESH-THIN,
   measured above). Not now.
6. HOLE FEATURE / counterbore: composes from two cuts today; doc_core standards (ISO 273) exist. Ergonomics, not now.
7. Revolve / pattern / mirror keys in the face: the document has them; face-only work. Not now.

SR1521 FEA-MULTIMATERIAL (a study over bodies of different materials)
Today: fea_core Study.material is ONE &Material; VolMesh has no per-element region; doc_core `study of=<one body>`,
one `material` per body (exists); a union of two bodies erases the face between them.
Needs: doc_core `study t1 of=[lug pin]` (each body keeps its own `material`; supports and loads name a face on
  either body, the word resolved on its own body); a body pair must TOUCH on co-surface faces (checked by the
  boolean's co-surface record, SR1337), else refused "the bodies do not touch".
Mesher: CONFORMING, not tied: mesh each body by the general road with the shared face's surface triangulation made
  ONCE and imposed on both (the CDT takes it as constraint), nodes merged by identity, a region index per tet; if a
  restart retiles the shared face (the VOLMESH-TIE defect) refuse "interface not conforming" by face name - no tie
  constraints (they add their own error and need a mortar to be honest).
Solver: per-element D (assemble), per-element alpha (thermal), stress_of per element; nodal averaging, ZZ recovery
  and the peak PER REGION (stress jumps at an interface; averaging across it is wrong); density per element (modal);
  reactions unchanged. kinds.rs (1,489 lines) is split first (pure move, SR1507's method).
Exact cases: (i) two bars in series, steel then 6061, 10x10x50 each, the four sides on rollers (uniaxial strain, a
  linear field T10 reproduces exactly): end displacement P L1/(M1 A) + P L2/(M2 A), M = E(1-nu)/((1+nu)(1-2nu)),
  sigma_zz = P/A in both and sigma_xx = nu/(1-nu) sigma_zz per material, to rounding; (ii) bimetal strip (s235 on
  6061, both have alpha) under dT: Timoshenko 1925 curvature kappa = 6 (a2-a1) dT (1+m)^2 / (h (3(1+m)^2 + (1+mn)
  (m^2 + 1/(mn)))) - beam theory, so pinned with a measured agreement and its Richardson rate, not to rounding.
Screen per body: "lug (al-6061-t6): peak <p> MPa at ..., factor of safety <f> against yield <the library's figure>"; "pin
  (steel-s235): ..." (one line per body, its own peak_trust); and ALWAYS "the bodies are glued where they touch: no sliding, no gap (contact is not modelled)"; a peak on
  the free edge of an interface is said in words with no number (a bimaterial free-edge peak is singular).
Refuses: contact / friction / a press fit; bodies that do not touch; a material without a needed figure, by body.
Cost: LARGE (doc_core + volmesh_core interface + fea_core per-element material through assemble / stress / estimate /
  peak / kinds + vugface_core). Note the steel pin in a lug is a CONTACT problem in life: glued it reads stiffer and
  the pin's bearing stress is wrong; the glued model is right for bonded / welded / overmoulded parts.
RECOMMEND: not in this arc's slots ahead of 1 and 2; build as its own two arcs (interface mesh first, then the
  solver and the screen) once the seat rules.

PROPOSAL: SR1522 MESH-QUADRIC, SR1523 EXPORT, SR1524 FILLET-CHAIN (with the fillet.rs split as its own commit),
SR1525 owed rows: CUT-CURVED (VUG-BREP-SSI step), VOLMESH-THIN, SHELL, FEA-MULTIMATERIAL as designed above.
Evidence for each commit under docs/dev/evidence/wave36-seat/vugnext/ with frames and a for-peter.md.
