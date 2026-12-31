# STRIAHOSTROADS commit P (SR1355): the field-path rename (MEASURE condition 7)

ONE script, rename-hostroads.py (in this directory): `forward` / `reverse`, code only (never after `//`), receivers `self.`,
`f.`, `old.`, the macro's `$f.`; `HostFacts`' own `tc` (its `impl NoteFacts`) skipped by name.
  Face.tc        -> Face.core.tc     (face::State::tc)
  Face.find_text -> Face.words.find  (face::WordState::find)
Run once, forward, over handlers/stria/src/nle_face.rs: 13 lines (no test file and no stria-view line names either field).
Proof: the forward file run through `reverse` reproduces the pre-rename file byte for byte (`cmp` rc 0). The struct field
lines, the constructor's two initialisers, one read hoisted out of a `&mut self.core` call (`let tc = self.core.tc;`) and
State's own default were hand edits, listed in the commit body.
