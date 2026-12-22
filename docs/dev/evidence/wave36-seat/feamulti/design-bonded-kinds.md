FEA-BONDED-KINDS (SR1638), the design that passed: frequencies and buckling over glued bodies. NOT BUILT but its first step (SR1661).

ALIGN: Vug (CODEX section 2); fea_core solves, doc_core words, vugface_core paints; callers vug-view and the UnaOS face; no kernel line, no
dependency, no_std; brep_core and volmesh_core not touched; BP-vug-1 and -4 kept.

THE SOLVER reads what the static road already has: each element's own stiffness (`Study::mats`, `Mats::at(e)`), its own density
(`Study::materials`, `Study::body_of(e)`). One body: the same bits, held by the kinds tests and digests unedited.

THE TYPES THAT MUST CHANGE
| type | today | needed |
|---|---|---|
| fea_core `Modal::density` (kinds.rs) | one `Derived<f64>`; only tests/kinds_modal.rs:95 reads it | the mass per body and whether any density is recalled |
| fea_core `Modal::mass_total` | rho x volume | the sum over the bodies, summed so that one body gives the same bits |
| fea_core `Buckling::static_result` (kinds/buckling.rs) | one body's `StudyResult`; nothing outside reads it | the bonded answer, or the whole's displacement alone |
| fea_core `Buckling::yield_factor`, `yield_withheld` | the one body's | `BondedResult::lowest`, WITH the body's name; withheld as crate::settled says |
| fea_core `inside_edges`, `thickness_of` in run_buckling_watched | one mesh | per body, each on its own mesh; the bond's own edges as crate::bonded `bonds_of` has them |
| doc_core `KindSolved::mesh` (study.rs) | `BodyMesh` of one body | the bodies side by side, as study_bonded.rs `assemble` makes them, and each shape on that numbering |
| doc_core `run_kind`, `solve_kind_watched`, `check_kind` | take one `Study` | a bonded road beside each, in study_bonded.rs |
| vugface_core study/kinds.rs | draws `solved.mesh` | nothing, if the mesh is made as above; its words name the bodies |
| doc_core lex_words.rs `KindOfSeveral` | refuses several bodies | only with a `contact`, said so: what is pressed changes with the load, so there is no one stiffness |

THE ORDER: 1 the frequencies in fea_core (`bonded::run_modal_watched` over `as_one`); 2 its document and screen, frames; 3 buckling in fea_core; 4 its
document and screen. Each green alone. kinds.rs has 766 lines to the cap, buckling.rs 739, study_bonded.rs 1,000, doc_core study.rs 420.

CLOSED FORMS
- Two bars end to end, held at one end, lengths L1, L2, areas alike: the first axial frequency w is the least root of
  tan(w L1 / c1) tan(w L2 / c2) = (E1 / c1) / (E2 / c2), c = sqrt(E / rho). Poisson's ratio at zero, or the sides on rollers, to stay with the
  bar's equation; one material twice must give c / 4L, and the same mesh unglued into one body the same bits or a stated difference.
- A two-material column, layers side by side and alike about both axes (a core in a sleeve, or three layers): Euler's load
  pi^2 (E1 I1 + E2 I2) / (4 L^2) held at one end; the transformed section. Not two unlike layers: that bends as it is squeezed and has no such load.
GO-REDS: one body's density for all; one stiffness for all; the lowest factor without its body; a contact let through.
