# STRIAKEYSDEFAULT (SR1312): what changes for a person on UnaOS (the EDL editor in the kernel Player)

Derived on the host by running both maps over every byte 0..=255: `face::word(KeyIn::Ring(b))` at 30b243bcb
(measure-before.txt) and at SR1312's tip (measure-after.txt). "sent" = the kernel's keyboard fold sends the byte
(drivers/xhci/mod.rs `hid_key_ascii`). No kernel file changed: the Player reads this table through `face::word` and
`face::ring_help_rows`.

| key | byte | before | after |
|---|---|---|---|
| Ctrl+z | 0x1A | nothing | undo |
| I / O / X | 0x49 / 0x4F / 0x58 | nothing | export mark in / out / clear (`mark in` / `mark out` / `mark clear`) |
| < / > | 0x3C / 0x3E | nothing | slide the clip one frame earlier / later |
| Ctrl+c / Ctrl+x / Ctrl+v | 0x03 / 0x18 / 0x16 | nothing | copy / cut / paste |
| Ctrl+l | 0x0C | nothing | link the selected clips |
| Ctrl+k | 0x0B | nothing | lock / unlock the track |
| Ctrl+d | 0x04 | nothing | duplicate the selection |
| Ctrl+t | 0x14 | nothing | trim clips to the export marks |
| Return | 0x0A | nothing (the map named it Ctrl+j) | nothing (the map names it Return; no row binds plain Return) |
| Ctrl+0..9, Ctrl+=, Ctrl+-, Ctrl+Return | 0x80..0x89, 0x8C, 0x8D, 0x8E | nothing (no key named) | nothing (named; no row is answered on UnaOS: Ctrl+Return `enter` needs the entry line) |
| Home / End | none sent | nothing (the map promised 0x91 / 0x92) | nothing (no byte; NLE-JUMP-ENDS-KERNEL-BYTES) |
| the help (`?`) | | 83 action rows + "164 more actions have no key here (...)" | 93 action rows + 9 reason rows: 144 need a chord this keyboard sends no byte of its own for, 2 are on keys this face takes before the editor (Left / Right), 1 each need the cancel road, the save, the timecode readout, the ripple-all tool, find, the export queue, 2 need the entry line |

On UnaOS each new key acts as every editing key there does today: the Player first selects the clip under the playhead
(vplay.rs `edit_key`), then runs the core's `EditorState::verb` (nosel-words.md).
