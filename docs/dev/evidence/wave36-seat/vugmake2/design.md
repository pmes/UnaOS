vugmake2 DESIGN, items 1 and 2 (MAKE-HELM-CHECKED SR1962, MAKE-HOLDER SR1963). No product code written; tree clean at 5eeba917.

ALIGN: (a) Helm holds the wheel, Vug computes, Comscan pumps (CODEX 2, 5). (b) One core each: helm (unaos/libs/sys/helm, linked by
comscan and so by una) and make_core (linked by doc_core, helm, comscan, pump_core); words in doc_core, which both Vug faces link through
vugface_core. Face-only: none. (c) BP-vug-3 changed (Helm takes a Checked), its sheet row and owed HELM-CHECKED / MAKE-HOLDER edited in the
same commits; BP-vug-1, 2, 4, 6 kept (f64, caller's Tol, pure, an older build refuses the new words by name). (d) LAWS 3, 4, 5; R104, R131, R143.
READ: whole, all the brief names, LAWS, vug.md, shape.md, CODEX, make_core's src except offset/rest/slice/print/plan/gcode and the end of op.rs.
NOT read: handlers.md (995 KB), ring3.md.

FACTS (searched at 5eeba917). No product code calls helm::machine::gate; only its tests. A program is armed in process: PumpDesk::arm takes a
Verdict; the bus names an armed digest only. So NO bandy change. vugface_core and vug-view do not depend on helm, and adding it changes
Cargo.lock: not done.

ITEM 1.
- make_core: Checked also keeps the Review of the program on the machine it was checked on, and `of`, the digest of the document it was
  checked for, given to verify in a new field Limits.of. Ask gains NotChecked { digest, what }: digest over the program's digest and the
  sentences. Refusal gains CheckStale.
- helm: gate(&Checked, of: u64, &Policy, &Approved) replaces gate(&Review, ..). The old form is taken out, or it would be the way round.
  `of` differs from the Checked's: Refuse with CheckStale, under every policy and approval. The NotChecked ask is always raised; no Policy
  level can drop it; only a person's approval of that very list does, so a changed list asks again. Pass is as today.
- doc_core: make::source(doc) is the digest of the document's own written text; check_make gives it. Any edit makes the check stale, also one
  that changes the part and not the program. Sentences for the new refusal and for each ask.
- LIMIT, stated and not cured: Verdict::Pass has public fields, and about 35 comscan tests build one by hand; code in the same process can
  still forge a pass. Sealing it edits comscan, not mine. Owed HELM-PASS-SEALED.
- LIMIT: no window arms a program today, so "shown where the person arms it" is the ask Helm returns with its sentences. The button is owed.
- Two seconds: `q` first says when the check will take more than two seconds, from an estimate of the meshing (a count over the body's round
  faces, fitted to the kept parts, figures given) and the forecast. Esc closes at once, as today; brep_core's meshing itself hears no stop
  and ends unseen on its thread. A true stop needs a watch in brep_core's tessellate: not mine, owed.

ITEM 2.
- Words: `holder tool=<n> stack=[[d0 d1 h] ..]`, sections from the tool's end (lf above the tip) up, each a cone or a cylinder; `nose
  stack=[..]`, on top of the holder. One holder a tool, one nose a document. Mill only: on a lathe or a printer refused in a sentence.
- They live in Setup (holders, nose), not in Tool or Machine: their literals are in comscan's and helm's tests. Setup stops being Copy.
- Clamps: by arithmetic in setup_check, at every edit, each section's widest radius against the clamp's box (over-refuses at a box corner,
  as the tool's own test does).
- Metal: in the first cutting run, before each move takes its metal, every section swept along the move against the stock left. A section is
  convex, so its distance along a move is found as the tool's is. Refused where both reach within half a cell's diagonal of one node: a touch
  is never missed, and a clearance under that is refused as too close to be sure, with the figure. The part lies in the stock left, and the
  sentence says when it is the part itself.
- Second way: in the tests, the least distance between the holder at many places of the move and the metal, worked out from the plain shapes,
  with clearances planted just over and just under the figure.
- Unchecked line: gone when every tool the program uses has a holder and the nose is stated; else it names the tool with none. A new line
  says the shapes are taken as stated, and nothing further up is checked.
- The forecast counts the sections' nodes.

PINS THAT TURN (nothing turned until you answer):
1. helm tests/machine_invariants.rs: every call gate(&rev(p), pol, ap) becomes gate(&checked(p), OF, pol, ap).
2. G1's bad() (a fast move outside the envelope) can no longer reach the gate, as verify refuses it. Old: Refuse with that refusal under 27
   policies. New: verify refuses it, and a stale check is Refuse under the same 27.
3. Expected verdicts gain the NotChecked ask. Old: Ask([FirstRun]). New: Ask([FirstRun, NotChecked]). Old: all-Pass policy gives Pass. New:
   Ask([NotChecked]) until approved. G2, G3, G4, G5, G6, G8, G9.
4. G8's leg with the FirstRun ask removed goes: such a review can no longer be made. Verdict::Unbound stays, since comscan matches it.
5. make_core and doc_core tests that write Setup or Limits out in full gain the new fields; no expected value changes.
6. vugface_core's first line on `q` may gain the two-second sentence on heavy parts.

--- VERDICT (main), items 1 and 2 ---
MEASURE: PASS as designed, the six groups of pins may turn as listed. Conditions: Checked sealed, `of` covers the document (stated), any
change is stale; NotChecked no policy drops, an approval is of that exact list; G1's old meaning held by verify; the holder's touch held by a
second road just under and over the clearance, the refusal gives mm and what to change, lathe holders owed; COMSCAN-VERDICT-SEALED,
VUG-ARM-BUTTON, BREP-MESH-STOP owed.
