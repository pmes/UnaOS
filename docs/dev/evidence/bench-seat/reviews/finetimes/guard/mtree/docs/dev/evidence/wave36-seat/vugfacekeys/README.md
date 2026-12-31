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

## SR1468, the edge (vessels/vug-view)

- `keys.rs`: `name(k)` and `mods(wire)`.
  - `name(k)` maps:
    - an AppKit function-key character to its NAMED GTK name;
    - `\u{7f}` / `\u{8}` to BackSpace, `\u{1b}` to Escape, `\r` / `\n` to Return, `\t` to Tab;
    - `KP_Enter` to Return, `Next` / `PageDown` to Page_Down, `Prior` / `PageUp` to Page_Up, `Backspace` to BackSpace;
    - anything else to itself.
  - `mods(wire)` maps bandy's bits to keyname_core's (Shift 1 to 4, Control 2 to 1, Alt 4 to 2, Super 8 to 8).
- `Viewer::key` names every key once; `BrowserKey` and each `BrowserText` character reach it.
- `Viewer::input` translates the press bits.
- view.rs's compile-time check now asserts each bandy bit's translation; the button numbers stay the identity.
- Moved pin, granted by the ruling, a spelling change only: tests/view.rs takes the core's ALT / SHIFT at its import
  line and the 5 core call sites (the wire calls keep bandy's MOD_ALT).
- tests/keys.rs (2):
  - **The walk:** every key the core handles (Left, Right, Home, End, Up, Down, BackSpace, Delete, Return, Escape, Tab,
    Page_Down, Page_Up) goes in from each spelling: the GTK name, the AppKit character (as text), the ring byte's
    name, the host control character (as key and as text), and the alias. The states are Save As, study screen,
    chooser, result, paged result, sketch line and plain view. Every spelling gives the same frame, the same field
    and the same page as the GTK name, and every key acts in at least one state.
  - **The class:** a core call given bandy's raw bit is not the edge's call, wherever the values differ. Shift+middle
    and Ctrl+middle dragged through the wire equal the core given its own bits, and differ from the core given the
    raw bits.
- Go-reds:
  - the edge's `\u{7f}` removed: fillet.rs:110 (erase) FAILED;
  - `mods` made the identity: the compile-time check fails (E0080); with that check also removed,
    `vugfacekeynames_raw_host_bits_are_not_the_core_bits` FAILED;
  - the core's `ring(0x7F)` spelled BackSpace: `vugfacekeynames_ring_edge_names_every_byte` FAILED at byte 0x7f.
- Suites (once, at this tree), 246 passed, 0 failed, in 339 s: keyname_core 2, vugface_core 95, vug-view 149 (its 5
  `frames_` tests skipped so the committed PNGs stay).
- `--no-run`: timeline_core, stria, nle, rc 0.
- The kernel (it links timeline_core under `videoplayer`) was not built. By reading, `Named::Tab` is appended last,
  so the `Named as u8` tie in vplay.rs is unchanged.

## ASK 2: AppKit glue, owed

The Mac drop is inline in the objc `keyDown:` method of a macOS-only module; there is no pure function to test. It is
QUARTZITE-MAC-ESC-TAB, owed: `bench-quartzite-mac-esc-tab.md` has the exact lines and what they should send.
for-peter.md says that on the Mac, Escape does not arrive yet.
