# VUGSTUDYSOLVE (SR1371) — results

`doc_core::solve_study(&StudyOut, Limits, Tol) -> Result<Solved, StudyFault>` (src/study.rs): the body meshed by
volmesh_core's swept road while it is one sweep (against the document's body), else the general road; fea_core run
under the CALLER's `Limits` (the machine's element count and bytes), each capped further by the study statement's
optional `elements=` / `budget=` (the smaller applies, seat condition 2); the mesh's heap (`VolMesh::heap_bytes`, its
body included) is taken off the byte cap before fea_core's own budget (seat condition 5); `TooLarge` names whose limit
refused and the figure needed; every other refusal at the statement it is about, with the statement's id and the face
word as written (seat condition 7).

## The proof table, through the document (tests/study_bench.rs, by name, rc 0, 7 passed)

Every row: text -> read -> replay -> `StudyOut` -> `solve_study`, then the same study built by hand on the SAME mesh
with every face picked by where it lies: displacement bit-identical (asserted). Material steel-s235 (E 210 GPa, nu 0.3);
every ratio is independent of E, so the document reproduces the SR1333 / SR1349 numbers themselves.

| row | benchmark | through the document | the benchmark's own figure | tolerance asserted |
|---|---|---|---|---|
| P1 | cantilever tip / Timoshenko, h 10/3 (SR1333) | 0.991179 | 0.991179 (PIN_T10_TIP) | within 1 % |
| P1 | mid-span sigma_zz / 30 MPa | 1.001132 | 1.001132 (PIN_T10_SZZ) | within 2 % |
| P2 | Lame h 2.5: hoop r_i, hoop r_o, u_r r_i, u_r r_o (SR1333) | -0.4374 / -0.0528 / -0.0065 / -0.0040 % | the same (PIN_LAME level 1) | within 1 % |
| P3 | guided cantilever, tip `kind=moved` 0.1 mm, h 10/3: reaction / closed (SR1349) | +1.7643 % | +1.7643 % (PIN_GUIDED) | within 2 %; energy identity 1.76e-11 (<= 1e-9) |
| P4 | `remote=` at 50 mm beyond the tip / `moment=`, h 5 (SR1349) | -0.9218 / -0.7075 % | -0.9218 / -0.7075 % (PIN_REMOTE) | within SR1333's band 1.0813 %; applied resultant to 1e-12 |
| P5 | two pins, `kind=cylinder`, `quarter=4` (SR1349): statics residuals R1y, R2y, R1x + R2x, pin 1 axial | 6.8e-10, -1.4e-9, 4.5e-10, -2.6e-11 N | statics | BALANCE_REL x P; pin split 1e-12 P |
| P7 | a bar made by a CUT, rollers, `pressure=-50` on the cutter face `[operand 1 [swept extrude s3l4]]`, general road | largest node error 3.9e-14 of the largest displacement | exact (T10 holds a linear field) | 1e-12 (PIN_EXACT) |
| P6 | P7 with `len` 120 -> 80 by `replay_with` (the bar 60 long) | 3.1e-14 | exact | 1e-12 |
| P8 | limits | see below | | exact |

Departure from design.md, said: design row P3 named SR1349's UNIFORM prescribed bar (c1). That closed form needs
nu 0 (only then does a gripped end leave the lateral contraction free); material_core's library has no nu 0 entry, so
the document cannot write it. P3 is SR1349's other prescribed closed form, the guided cantilever (c2), whose figure
the document reproduces exactly; P6 (the param) moved onto P7's exact bar for the same reason.

## P8: the limits (seat condition 2), pinned sentences

- The worked cantilever (h 5, no caps) solves in a 64 MiB window: 12,223,183 bytes (study + mesh).
- `TooLarge: study t1 (line 13) needs 1080 elements, past this machine's limit of 100; a coarser h asks for less`
- `TooLarge: study t1 (line 13) needs 1080 elements, past the document's elements=50; raise or remove elements=`
- the smaller applies both ways: document 50 under machine 100 -> Document; machine 100 under document 5000 -> Machine.
- `TooLarge: study t1 (line 13) needs 3461212 bytes, past this machine's limit of 2000000; a coarser h asks for less`
- `TooLarge: study t1 (line 13) needs 3461212 bytes, past the document's budget=2000000; raise or remove budget=`
- the mesh alone past a 1000-byte limit refuses `TooLarge { what: "bytes" }` before fea_core runs.
- `press (line 25): LoadOnSupport: load press is on [operand 1 [extrude cap_end 0 0]], held by support hold` (a load and a support on the two parts of ONE merged face, a flush join).
- `study t1 (line 7) did not mesh: MeshTooCoarse: at h 20 the sketch entity k spans more than 45 degrees of its circle per element edge; h=3.926991 or quarter=<n> meshes it`

Go-red: gored4-doc-study-bench.txt (a force's vector reversed on its way to fea_core: P1 FAILED "tip within 1 %";
restored byte-identical). The design named a support / load face swap; one statement of this road cannot swap them
without breaking the types, so the mutation miswires the load's value instead.

## The full suites, once (R143), and the two pins they caught

`cargo test --offline --locked --no-fail-fast -p volmesh_core -p fea_core -p doc_core` (sr1371-full-suites.txt), started
at load 5.53: 282 passed, 2 failed, both pins this arc moves and the by-name runs had not covered:

- volmesh_core tests/uniform_identity.rs hashes every boundary triangle's Debug text, which held the `name` field SR1364
  deleted. The hash now rebuilds that text with the Name read off the triangle's face on `VolMesh::body`; with the
  pins UNCHANGED it passes (sr1371-uniform-identity-byname.txt): every uniform mesh's nodes, tets, boundary, face Ids
  and Names are the measured bits.
- fea_core tests/estimate_cost.rs pins `Cost.bytes` exactly: 12,106,019 / 2,856,158 / 16,678,902 become 12,103,203 /
  2,854,926 / 16,667,382 (8 bytes per boundary triangle, SR1364's keying), the same moves results-sr1364.md lists for
  stream_peak (sr1371-estimate-cost-byname.txt, passed).

Those two binaries re-ran by name after the edit (the second started at load 7.59, above the brief's 6: said). The
suite was not re-run (R143); the tree it ran differs from the committed tree only in these two test files.
Names: names-vs-seat.txt — every test name of the three crates in the seat's 597-test run is present; 18 test fns
added by the arc (testnames-diff-sr1371.txt, none removed or renamed).

## Seat conditions 4 and 5

- no_std: `cargo check --offline --locked -p <crate> --no-default-features` rc 0 for volmesh_core, fea_core, doc_core
  (nostd-check.txt); go-red gored5-nostd.txt (a `std::` path in doc_core: E0433, restored byte-identical).
- The faces, unchanged: `cargo test --offline --locked --no-run -p vugface_core -p vug-view` rc 0, 17 test executables
  (sr1371-faces-norun.txt); `git status` shows no change under either.
- doc_core's cost (doc_core-cost.txt): 19 -> 22 distinct packages (material_core, volmesh_core, fea_core); a fresh
  `cargo build -p doc_core` 14.1 s -> 25.6 s (the second at load 5.86, the first at 1.27).
- The mesh body's heap: results-sr1364.md (6,084 to 6,516 bytes, 0.5 to 2.6 % of a mesh); counted in `solve_study`'s
  byte limit (the mesh is taken off before fea_core's budget, P8's 1000-byte case refuses on the mesh alone).
