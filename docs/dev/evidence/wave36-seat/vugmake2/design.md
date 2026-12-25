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

--- items 3 to 5 ---
vugmake2 DESIGN, items 3 to 5 (SR1964 MAKE-SIDES, SR1965 MAKE-SINK-BEVEL, SR1966 MAKE-TURN-INSIDE, SR1967 MAKE-PART-OFF, SR1968
MAKE-THREAD-CUT). Items 1 and 2 are committed: 95ba6f4c8, 5781230c1. No product code of items 3 to 5 written.

ALIGN: (a) Vug computes, Helm gates, Comscan sends (CODEX 2, 5). (b) Capability in make_core (no_std), the document's words in doc_core; both
Vug faces link them through vugface_core. Face-only: none. (c) BP-vug-1, 2, 3, 4, 6 kept: new words refuse by name in an older build, a
document without them reads, writes, replays and makes the same moves (tests/typed.rs digests). (d) LAWS 3, 4, 5; R104, R131, R143.

ITEM 3, SR1964. `side <id> down=<flat face's word> | up=[x y z]  zero=[x y z] [x=[x y z]] [under=<mm>]`.
- What stands after the line belongs to that side until the next: operations, clamps, holders, and optionally a machine of its own with its
  axes and tools (a shaft is turned on one and milled on another). What stands before the first `side` line is the first side, as today.
  Without a machine line the last machine goes on, its clamps dropped.
- `down=` must be the face the part would stand on: a body that reaches below it is refused. `zero` is the design's point where the
  machine is set to 0. `x=` the design's direction along the machine's X; without it the design's own x laid flat.
- Operations keep their one code: the body, the holes and the profiles are moved into the side's frame by brep_core's own rigid motion.
- One program a side. Replay gains `later: Vec<SideOut>`; `program`, `op_moves`, `make_at` stay the first side's, so no caller changes.
- The stock of a later side: the first stock less every sweep of the earlier sides' moves, each worked out exactly on the new lattice by
  carrying the node back into the side it was cut on. Not a copy of the earlier lattice, which would blur it. A turned side is carried by
  its half section. The arithmetic (floor, top, fast moves) takes the box round the first stock as it lies: it can refuse early, never late.
- doc_core check_sides checks them in order, each against what the ones before left; the first refusal ends it. Each gives its own Checked,
  whose list says: checked as if side <a> had been run to its end, and the part set down on <face> with zero at <x y z>.
- `q`: each side's lines under its name, every path drawn where it cuts. No new key.
- Cases: the kept shaft turned, then its keyway milled; a flange drilled from one side and counterbored from the other.
- Refused in words: a lathe or a printer as a later side (owed MAKE-TURN-ROUND).
- LIMIT: Helm cannot know that side a was run before side b is armed. The sentence is asked; the order is not held. Owed SIDES-IN-ORDER.

ITEM 4, SR1965. A new tool kind `chamfer` (`dc=` widest, `tip=` flat at the point, `angle=` whole angle, `lf=` `apmx=` `nof=`), simulated
as the drill's shape is, with a flat tip.
- `countersink on=<hole or a pattern of one>`: straight down to where the cone is as wide as the hole's csink. Refused: another angle, too
  narrow a tool, a tip wider than the bore, no countersink there.
- `counterbore on=..`: a flat end mill as wide as the counterbore, said to cut at its centre, to its depth. Refused otherwise, naming
  `pocket on=`, which still makes it.
- `bevel on=<chamfer>`: along each edge the model chamfers, with the tool's cone lying on the chamfer. Straight edges and whole circles round
  the upright. Refused: another angle, a chamfer that faces down or stands off the upright, one wider than the tool, any other curve.
- A cone fed straight down is refused where metal stands under its tip.

ITEM 5, each its own commit.
- SR1966: `drill on=<revolve> to=<mm>` on the lathe's axis, then `bore on=<revolve>` with a tool kind `boring` (the turning tool's nose and two
  edges, and `dmin=`, the least hole it enters). The path is the turning path with the radius mirrored; the check holds the metal and the
  part the same way. Refused: a hole narrower than dmin, deeper than lf, a wall the edge cannot follow, an undercut.
- SR1967: `part_off on=<revolve>` with a tool kind `parting` (`width=`, reach by lf): in to the centre line behind the part. Refused: past its
  reach, a blade that comes to the chuck or into the part, any operation after it on that side. The metal behind the cut is then gone for
  the sides that follow.
- SR1968: `cut_thread on=<thread>`: the thread the document names on an outside, LinuxCNC's G76. Pitch from the model; depth 0.6134 of it, from
  the ISO profile, RECALLED and said so. Arithmetic holds the run in, the run out, the chuck, and a spindle speed that keeps the feed within
  the axis. The cut itself is not simulated, as the model has no thread shape: said among what was not checked. Refused: grbl, Marlin, a hole's thread,
  one that ends against a shoulder with no room.

ONE QUESTION. Today no cut goes deeper than the tool's lf=, because above that nothing had a shape. Where a holder is stated, the holder check
answers it exactly, so a short tool could work deep in a wide cleared pocket. I propose to let the holder check decide there. Without a
stated holder nothing changes. Yes or no?

PINS. None that I know of turns. A new What and Refusal add rows to doc_core tests/words.rs. If I find one, I send it first.
ONE DEVIATION in item 1: a comment at the end of a line is dropped when a document is read, so that change is not seen as stale. A comment
on a line of its own is.
SIZE: item 3 is the large one. If I must stop early I stop after a whole item, in the order given.

--- VERDICT (main), items 3 to 5 ---
MEASURE: PASS as designed, in that order. YES on reach, where the tool's shank above its flutes is in the check as a shape that does not
cut. Item 3: a later side's stock held to an independent sum on the two cases; side b's clamps and holders against what side a left; the
unchecked list says side a was run and the part set down as stated; `of` covers every side; the setting-down exact enough that two people
set it alike. Item 4: tip and angle against the model within a stated tolerance, both figures. Item 5: 0.6134 marked recalled; part_off
leaves the stated stub, never past centre by more than a stated amount; a bore into the chuck length or under dmin refused with figures;
the thread's passes within the tool's depth per pass, the first lines say the spindle must be synchronised.
