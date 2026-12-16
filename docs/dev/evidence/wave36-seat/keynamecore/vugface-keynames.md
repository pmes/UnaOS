# VUGFACE-KEYNAMES (owed, the CAD line): vugface_core's own key names against keyname_core

Measured read-only at origin/exec-rmbp-vugpattern 96c5a03cf (the newest CAD ref carrying unaos/libs/cad/vugface_core),
against keyname_core at KEYNAMECORE (SR1399). vugface_core is NOT changed in this arc.

## The two DISAGREEMENTS
1. **0x7F.** vugface_core sketch.rs:1140 reads `"\u{7f}"` as `FieldKey::Backspace`. keyname_core `NAMED` gives 0x7F to
   `Named::Delete`: the kernel fold's Delete key (`hid_key_ascii`, usage 0x4C -> 0x7F).
2. **The modifier bits.** vugface_core view.rs:26-30 has `MOD_SHIFT = 1 << 0`, `MOD_CONTROL = 1 << 1`, `MOD_ALT = 1 << 2`.
   keyname_core has `CTRL = 1`, `ALT = 2`, `SHIFT = 4`, `META = 8`.

## The rest
- **help.rs `SHORTCUTS`** ("THE key table and its in-face reader", help.rs:4-41) is help text only: it holds no key name
  table and no bytes.
- **sketch.rs:1131-1144 `FieldKey::of`** is vugface_core's own copy of key names and characters:
  - The GTK names Left, Right, Home, End, Up, Down, BackSpace, Delete, Return and Escape AGREE with `NAMED`'s.
  - The AppKit private-use characters U+F702 Left, U+F703 Right, U+F729 Home, U+F72B End, U+F700 Up, U+F701 Down and
    U+F728 Delete AGREE.
  - The bytes `\u{8}` BackSpace (0x08), `\n` Return (0x0A) and `\u{1b}` Escape (0x1B) AGREE.
  - Vug adds the spellings "Backspace", "KP_Enter" and `\r` (0x0D), which `NAMED` does not carry. The kernel fold sends
    LF for Return and keypad Enter, and never 0x0D.
  - Vug reads no arrow ring byte (0x1C-0x1F) and no Page byte (0x8F / 0x90): `FieldKey::of` reads names, not ring bytes.
