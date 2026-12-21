# Estimate coverage (FEA-ROUND-HOLE seat condition 1, SR1410)

The coarser mesh must not lie. SR1408's octree and SR1409's grade mesh a round hole in fewer elements, so the same study
is also solved on the finer mesh SR1407's cut gave: grade 1.3 with the lower-bound octree, by a direct call to
volmesh_core, then the same fea_core study. The study's own SR1335 estimate on the new mesh is compared with what moved.
doc_core tests/study_round_fine.rs, dev profile:
- energy bound = ρ² / (1 − ρ²), with ρ = `estimate.relative`;
- peak = the maximum nodal von Mises; its measure is |`estimate.peak_gap`|.

| part | tets new / finer | energy moved | energy bound | peak new / finer (MPa) | peak moved | peak_gap |
|---|---|---|---|---|---|---|
| round-hole cantilever | 11,823 (PCG) / 27,312 (PCG) | 2.286e-4 | 1.152e-3 (ρ 0.0339) | 87.688 / 86.381 | 1.490e-2 | 2.704e-1 |
| lug through a document | 2,025 (envelope) / 2,616 (envelope) | 1.005e-4 | 1.122e-3 (ρ 0.0335) | 303.566 / 300.267 | 1.087e-2 | 9.433e-3 |

READING. `peak_gap` is a consistency measure between the recovered and the reported peak. It is not a bound on the
peak's mesh dependence: on the lug it reads 0.94 % where the two meshes differ by 1.09 %. The energy estimate covered
both parts, by a factor of about five (round hole: 1.15e-3 against 2.3e-4) and eleven (lug: 1.12e-3 against 1.0e-4).
By the seat's ruling (option (c)), SR1410 asserts the energy on both parts and prints and records the peak difference
without asserting it. Every place the peak estimate is worded for a person or a caller now says what it is (the
results-sr1410.md list). A sound statement of how far a peak stress can be trusted (a two-level Richardson) is the next
arc, FEA-PEAK-ESTIMATE (SR1421 onward).
