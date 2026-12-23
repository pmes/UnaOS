SR1736 FEA-CONDUCTION, design. Steady heat: a temperature that differs from place to place, and the stress it makes. No product code yet.

ALIGN
(a) Vug, shared-core. (b) BP-handlers-4, R104: conductivity in material_core; new fea_core src/heat.rs; words in doc_core; rows and lines in vugface_core. Callers vug-view and
the UnaOS face. No dependency, no kernel line, no_std. (c) BP-vug-1, -2, -4 kept. (d) LAWS 3, 4, 5. brep_core and volmesh_core not touched. geom_core: used, not changed.

UNITS. mm, N, s: k in W/(m K) is the same number in N/(s K); power in mW inside, W in the document.

1. THE FIGURE. Field::Conductivity, Kind::Conductivity, two units (W/(m K), and BTU/(h ft F) if a source needs it). Recalled: s235 53.3 (EN 1993-1-2 at 20 C), 6061-T6
167, ss-304 16.2, brass-c360 115. a36 absent. Taken as the same at every temperature, and said.

2. THE ELEMENT MATRIX. k integral grad N_i . grad N_j on element::stiffness_rule, one unknown a node, the T10 the stress study is on, the same mesh. A face that loses heat to
air adds h integral N_i N_j (degree 4 on the 6-node face: a rule that integrates it is to be checked in quad.rs, or added with its monomial test).

3. THE SOLVE. SymCsr as for the stiffness; held temperatures eliminated as moved supports are; EnvelopeFactor where its plan is within ENVELOPE_FLOPS, else solve_pcg with
IC(0). (Smoothed aggregation needs rigid modes: not used.) Checked after: the heat in is the heat out, to balance_rel. Refused: no face with a held temperature or a film
("nothing says how hot it is"); heat with a contact (what crosses a joint that is not glued has no figure here); heat with a frequency, a buckling or cycle=.
Glued bodies share their nodes, so heat crosses a bond whole; said.

4. THE WORDS, on a face of the study, one new statement, every temperature counted from the one the part was made at, as `temperature=` is:
    heat h1 study=t1 face=[..] held=80              the face kept 80 K up
    heat h2 study=t1 face=[..] power=25             25 W into the face, spread evenly
    heat h3 study=t1 face=[..] film=10 air=0        W/(m2 K) to air that far from it
A study with a `heat` takes no `temperature=` (the two say the same thing twice). Its supports and loads act as today. Screen: `heat` rows with the loads; the result says
the hottest and coldest place, the watts through each face, and that strengths and conductivity are at room temperature.

5. ONE FUNCTION FOR THE STRAIN. Today `[f64; 6]` a body is read in SIX places, not five: thermal::force, element::gauss_stress_th, the nodal average in result::field,
estimate::energy_integral, the energy density in settled, and bonded::bonds_of, which compares two bodies' strains to tell unlike metals. One type, thermal::Warm, with
`strain(e, xi)` as its only reader, replaces the array in all six; bonds_of compares the strain per kelvin.
- Uniform: it hands back the six numbers of today, worked out once, so every study without `heat` is the same bits (stream_identity, result_bytes, the thermal tests).
- Varying: per kelvin times the temperature AT THE FOUR CORNERS, linear between them. The strain of a T10 is linear, so a full quadratic temperature would put a stress
  into elements that should hold none.
The source scan of tests/thermal.rs grows to hold that no other file reads a thermal strain.

6. CLOSED FORMS
- a slab, one face held at 80, the other at 0: a straight line, k A dT / L watts; held and with a film: the two resistances in series.
- a tube held inside and out: T = Ti + (To - Ti) ln(r / a) / ln(b / a), the watts 2 pi k L dT / ln(b / a).
- the free bar with a straight line across it: it bends to 1 / R = alpha dT / d and holds NO stress.
- the tube's thermal stress (Timoshenko and Goodier): hoop at the bore and outside, ends held flat (plane strain) and that same case with the net pull taken off.
- two metals glued, heat through both: the bond's temperature by the resistances; one body cut in two and glued is one body.
Go-reds: corner temperatures replaced by their mean; one conductivity for both metals; the film's matrix left out; the strain read past Warm.

COMMITS: SR1736a Warm alone, every pin unmoved, whole fea_core; SR1736b heat.rs with its closed forms; SR1736c words, screen, frames.
MOVES: no pin or digest but the figures' count in material_core and the reader's list of verbs.
SIZE, by eye: heat.rs 300 to 400 lines, Warm about 80, words and screen about 300, tests beside. The whole fea_core suite takes 15 to 25 minutes here under the load gate and runs before each of
the three commits. NOT MEASURED: anything above; no prototype was made.
