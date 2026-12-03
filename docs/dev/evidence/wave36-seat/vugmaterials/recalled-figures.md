# VUGMATERIALS (SR1323): the recalled figures, the checklist a person reads against each document

Every figure below is `Provenance::Recalled` in `unaos/libs/cad/material_core/src/library.rs`: entered from memory of the
named document, NOT read against it in the container that built it (MEASURE condition (a)). Reading one against its
document and finding it right changes that field's provenance to `Checked { by, date }` (a data edit); finding it wrong
changes the figure or makes the field absent.

| id | field | figure as published | basis | document and clause to read |
|---|---|---|---|---|
| steel-s235 | density | 7850 kg/m^3 | typical | EN 1991-1-1 Table A.4 (steel) |
| steel-s235 | young | 210000 MPa | typical | EN 1993-1-1 §3.2.6 |
| steel-s235 | poisson | 0.3 | typical | EN 1993-1-1 §3.2.6 |
| steel-s235 | yield | 235 MPa | minimum | EN 1993-1-1 Table 3.1 (S235, t <= 40 mm) |
| steel-s235 | ultimate | 360 MPa | minimum | EN 1993-1-1 Table 3.1 (S235, t <= 40 mm) |
| steel-s235 | expansion | 12 x 1e-6 /K | typical | EN 1993-1-1 §3.2.6 |
| steel-a36 | density | 490 lb/ft^3 | typical | AISC Steel Construction Manual (weight of steel) |
| steel-a36 | young | 29000 ksi | typical | AISC 360-16 (E) |
| steel-a36 | yield | 36 ksi | minimum | ASTM A36/A36M |
| steel-a36 | ultimate | 58 ksi | minimum | ASTM A36/A36M (tensile 58-80 ksi) |
| steel-a36 | expansion | 6.5e-6 /degF | typical | AISC Steel Construction Manual |
| al-6061-t6 | density | 2.70 g/cm^3 | typical | ASM Handbook Vol. 2, 6061-T6 |
| al-6061-t6 | young | 68.9 GPa | typical | ASM Handbook Vol. 2, 6061-T6 |
| al-6061-t6 | poisson | 0.33 | typical | ASM Handbook Vol. 2, 6061-T6 |
| al-6061-t6 | yield | 276 MPa | typical | ASM Handbook Vol. 2, 6061-T6 |
| al-6061-t6 | ultimate | 310 MPa | typical | ASM Handbook Vol. 2, 6061-T6 |
| al-6061-t6 | expansion | 23.6 x 1e-6 /K | typical | ASM Handbook Vol. 2, 6061-T6 (mean 20-100 C) |
| ss-304 | density | 8.00 g/cm^3 | typical | ASM Specialty Handbook: Stainless Steels (304, annealed) |
| ss-304 | young | 193 GPa | typical | ASM Specialty Handbook: Stainless Steels (304, annealed) |
| ss-304 | yield | 205 MPa | minimum | ASTM A240/A240M (304, annealed) |
| ss-304 | ultimate | 515 MPa | minimum | ASTM A240/A240M (304, annealed) |
| brass-c360 | density | 0.307 lb/in^3 | typical | Copper Development Association, C36000 data |
| brass-c360 | young | 14000 ksi | typical | Copper Development Association, C36000 data |
| pla | density | 1.24 g/cm^3 | typical | NatureWorks Ingeo 4043D technical data sheet (specific gravity) |
| petg | density | 1.27 g/cm^3 | typical | Eastman Eastar Copolyester 6763 data sheet (specific gravity) |
| abs | density | 1.04 g/cm^3 | typical | INEOS Styrolution Terluran GP-35 data sheet (ISO 1183) |
| pa6 | density | 1.13 g/cm^3 | typical | BASF Ultramid B3S data sheet (ISO 1183) |

Left ABSENT under MEASURE condition (b) (not recalled to their printed precision; each refuses `MaterialField`):
ss-304 expansion (17.2 vs 17.3 x 1e-6 /K in the sources recalled), brass-c360 yield / ultimate (temper and size
dependent) and expansion, pla young / yield, petg yield, abs young / yield; and, as designed, poisson for steel-a36,
ss-304, brass-c360 and every polymer, and every polymer's ultimate and expansion, and pa6's mechanical figures.

Test-only references (in the test comments, not library data): EN 1993-1-1's "G ≈ 81 000 N/mm²" and ASM's 26 GPa
(6061-T6 shear modulus); NIST SP 811 (2008) App. B factors.
