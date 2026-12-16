# VUGFACE-KEYNAMES (SR1467-SR1468): the face core reads names; the host translates once at its edge

Before: the face core's one key table (`sketch::FieldKey::of`) read the GTK names AND the host spellings (the AppKit
function-key characters, `\u{7f}`, `\u{8}`, `\u{1b}`, `\r`, `\n`, `KP_Enter`, `Backspace`), the study screen and the
journal read `\t`, `PageDown`, `Next`, `PageUp`, `Prior`, and the modifier bits were bandy's wire values (Shift 1,
Control 2, Alt 4). The UnaOS face, which reads ring bytes, would have had to spell its keys as the Mac does.

## keyname_core (e61de9d9c, the shared-vocabulary change)

NAMED gains a Tab row (no ring byte) and the Page rows' AppKit characters U+F72C / U+F72D. Bench note:
`bench-keyname.md`.

## SR1467, the core

- `vugface_core::keys`: re-exports keyname_core's bits (CTRL 1, ALT 2, SHIFT 4, META 8), `Named` and `NAMED`.
  - `named(k)` is a NAMED GTK name and nothing else.
  - `ring(b)` is the UnaOS face's edge: a ring byte as the name the core reads.
  - `untypable(c)`: a control or AppKit function-key character, which no field types.
- `FieldKey::of` reads `keys::named` only.
- `field_char` refuses an untypable character, so a raw DEL that reached the core types nothing rather than a glyph.
- The study screen and the journal read `Tab`, `Page_Down` and `Page_Up` only.
- The presets read keyname_core's bits.
- Tests: tests/keys.rs (4).
  - Every NAMED name and its field key; every host spelling is no field key and types nothing.
  - The bits, and the presets on them.
  - The ring edge on all 256 bytes.
  - The help tables' key columns as at 493947db6.
  - face.rs and leaves.rs: one import line each (`keys::{ALT as MOD_ALT, SHIFT as MOD_SHIFT}`), bodies unchanged.
- Go-red: `"\u{7f}"` put back into `FieldKey::of`. `vugfacekeynames_field_keys_are_names_only` FAILED at
  `"\u{7f}": a host spelling, the edge's to name` (left Some(Backspace), right None).
- Between SR1467 and SR1468, vug-view does not build: its compile-time check names the old `MOD_*`. That is the
  ruling's split (the core, then the edge).
