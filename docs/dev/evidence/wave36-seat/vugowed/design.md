vugowed DESIGN (SR1515 FEA-OWED + SR1516 MATERIALS-TEST-IN-SOFTWARE), cut 72627c11f, tip 4ab003b4d
Done so far: SR1513 0d817ca58 (journal.rs/sketch.rs split, pure moves, 99+160 green, frames identical but seconds);
SR1514 4ab003b4d (held-face buckle test 85.46 s -> 44.53 s alone, full case #[ignore] release, go-red seen).

ALIGN:
(a) CODEX §2 Vug (3D) "CAD viewing, editing, and CAM/Slicing"; material_core's CHARTER: Vug owns CAD and its
    materials analysis.
(b) BP-shape-2 / BP-handlers-4 / R104: every answer below lives in no_std cores: fea_core (the analysis),
    material_core (the data), doc_core (the statement and Solved), geom_core (algebra only); vugface_core (itself a
    no_std core) turns them into words; the host face vessels/vug-view only paints and runs the Job thread. Callers:
    vug-view (host) links vugface_core + doc_core today; unaos/crates/user-vug links NO cad core at this cut (its
    Cargo.toml has no dependencies: vug.md's F2 leg). Nothing I build lands outside the cores; I add nothing to either face.
(c) Kept: BP-vug-1 (f64), BP-vug-2 (one Tol), BP-vug-4 (pure, no_std), BP-handlers-4, BP-shape-2. No sheet row changes;
    a built item gets its clause in vug.md §1 (fea_core's row) in place.
(d) LAWS §3 (one arc, blueprint front gate, ledgers), §4 (executor), §5 (go-red by mutation; a check that cannot fire).

SR1515 — THE FEA OWED LIST (measured from feafollow/feakinds evidence and LEDGER SR1491-SR1507)
1. Bracketed result's upper end (SR1502 owed). Today: a pulled rod that does not settle reads "it does not buckle
   below 351,700 times these loads ... could not be told"; upper end never said, no shape. Not wrong, just bounded.
   Build: shift-invert LOBPCG preconditioned by the factor of K + lo Kg. Pin: the bisection brackets (h 10 rod 351,809;
   strip [3.561663, 3.561666] vs LOBPCG 3.5616629). Cost: medium (kinds.rs, a second factor). The number is a held-edge
   artefact hundreds of thousands times the load: nothing a person acts on. RECOMMEND: NO.
2. Tension certificate past ENVELOPE_FLOPS 7e8 (= about 11k-13k DOF on the FEA-SCALE parts: cantilever h 4 11,322 DOF
   5.11e8, h 3.7 13,338 7.05e8). Today a tension part past that whose search does not settle is REFUSED
   "EigenNotSettled ... no frequency or factor is given": a real part at 20k-300k DOF cannot be told it does not buckle.
   Build: the check gets its OWN cap (CHECK_FLOPS) instead of the static road's crossover constant (SR1470 tuned 7e8 for
   envelope vs SA speed, irrelevant to a check SA cannot make), bounded by the existing margin rule
   check_margin_needed(widest) <= tau and the byte budget, and stated in Cost before it starts (run_watched). Pin: the
   rods h 10 / 7 / 5 vs SR1502's bisection, the 62k strip vs LOBPCG, and the first refused size now answered; time per
   factor at the new cap (1.8e9 madds/s measured). Cost: small. RECOMMEND: YES (cheap, turns a refusal into an answer).
3. FEA-FIELD-ONE (SR1335 owed, "once graded meshes exist": they do, SR1336). Today the screen colours the averaged field;
   the recovered field's peak differs (cantilever clamp h 10 +12.49 %, Lame +6.70 %) and peak_trust already SAYS that gap
   (C). Nothing is said wrongly. Build: choose one field per point class against Kirsch 3 sigma, Lame, beam theory at
   every SR1333 sample point on graded meshes. Cost: medium-large, research. RECOMMEND: NO (later).
4. Mode legend on a bracketed result: CLOSED by SR1505 (FEA-BRACKET-FACE, frame 20b: no legend, bar or notes when
   draws is false; go-red recorded). Nothing owed.
Also on the lists, not recommended now: SR1505's zone that follows the local section (advice only since SR1506), SR1501
most_blocks scratch (read, not measured), SR1495 per-stage profile at 295k, FEA-ENVELOPE-DRIFT, VOLMESH-TIE.

SR1516 — "DESIGNS CAN BE TESTED IN SOFTWARE": WHAT IS THERE, WHAT IS MISSING (measured in the tree)
Data material_core carries (field.rs Field): density, E, nu, yield, ultimate, expansion (+ the transverse set).
No fatigue / endurance figure, no conductivity, no temperature dependence. Absent per entry: a36 nu; ss-304 nu,
expansion; brass-c360 nu, yield, ultimate, expansion; pla/petg/abs/pa6 everything mechanical. All Recalled.
What the study compares: safety factor = design_strength (yield by von Mises, else ultimate by max principal) at the
peak, with peak_trust's estimate and a singular peak's number withheld (frame 06: "factor of safety 0.7858 against
yield 235 MPa ... the part yields at the peak"); outside-linear vs yield/E; modal uses density; buckling's yields-first
vs yield. Gravity is ALREADY a load on the screen (doc_core LoadKind::Gravity, rows.rs:177 default -9810 mm/s^2).
Safety against yield at the peak with estimate honesty is ALREADY built (VUGSTUDYFACE); "per body" needs a study of
several bodies (FEA-MULTIMATERIAL, owed): not this arc.
The three most valuable missing answers, in my order:
A. REACTIONS IN NEWTONS AT EACH SUPPORT (choose a fastener). fea_core already computes Result.reactions (force, moment
   about the balance centre, and for a cylinder support PinReaction: axial, shear, direction); doc_core's Solved carries
   it; NO line of vugface_core or doc_core says it (grep: 0). Build: fea_core `reaction_lines` (the sentence built in
   the core, like buckling_lines): per support by its name, the force in N, the moment about THAT face's own centroid
   (M_c = M_o - (c - o) x F; fea_core adds the face centroid), "pulls on" / "pushes on"; a pin: "the pin carries
   <shear> N across it and <axial> N along it". Screen: those lines in the result block. Refuse to say: a bolt size or
   that any fastener is enough (no fastener strength exists); a share per bolt (a Fixed face is not a bolt pattern:
   say "the face's total"); anything friction or contact; a node held by two supports is counted on the first (said).
   Pins: cantilever clamp reaction = -P and moment P L about the clamp face's centroid (closed); the two-pin plate by
   statics, R2y = 65 P / 30 = 2166.67 N and R1y = -1166.67 N (two_pins.rs, P 1000 N), the WORDS carrying those numbers;
   the bar under its own weight: reaction = rho g V (gravity.rs). Cost: small.
B. THERMAL EXPANSION AS A LOAD (a uniform temperature change). material_core has alpha for s235 and 6061 (ss-304 absent
   -> refuse MaterialField Expansion by name). Build: fea_core Load::Temperature { delta } : f_th = int B^T D eps_th dV,
   and EVERY stress path (averaged, recovered, ZZ estimate, peak, prestress for buckling) uses sigma = D (eps - eps_th)
   through one fn; doc_core `temperature=<K>`; one screen load row. Pins: free bar dT: zero stress to rounding and
   elongation alpha dT L exactly (linear field); bar between two Rollers: sigma_zz = -E alpha dT uniform; box held by
   rollers on all six faces: hydrostatic -E alpha dT / (1 - 2 nu); Gauss rule exactness by the existing monomial tests.
   Screen says: "a uniform temperature change of +80 K (expansion 1.2e-5 /K, EN 1993, recalled)". Refuse: a non-uniform
   temperature (no heat solve), any statement about strength at temperature (yield taken at the source's temperature:
   said), a material without alpha. Cost: medium (touches result.rs/estimate.rs stress sites; bits of every study with
   no temperature unchanged, pinned).
C. FATIGUE ESTIMATE FOR A LOAD THAT REPEATS. No data exists. Build: material_core Field::Fatigue (a sourced fatigue
   strength AT a stated cycle count and R ratio, e.g. 6061-T6 at 5e8, ASM) and a fea_core Goodman check of the
   alternating / mean von Mises at the peak for a load cycling 0..F or -F..F; screen: "repeated 0 to the load: fatigue
   factor 1.4 against <figure> MPa at 5e8 cycles (source, recalled), smooth polished surface assumed". Pins: Goodman /
   Gerber arithmetic on a smooth bar in axial load (Shigley worked example), the screen's factor equal to the hand
   number. Refuse: a life in cycles past the figure's count, a singular peak (a notch needs Kf), welds, printed or
   plastic parts, any material without the figure. Cost: medium, and the DATA is the risk (no figure today, each one
   must be sourced). RECOMMEND: next arc, after a person names the figures.
Not chosen: gravity (built), safety vs yield at the peak (built), per-body safety (needs multi-material).

I PROPOSE: SR1517 = A (reactions in words, core-built). SR1518 = B (thermal load). Of SR1515 only item 2 is worth
building now; I can add it as SR1519 if you rule it, else it stays owed with this measure. Fatigue (C) owed with its data.
