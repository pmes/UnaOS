# KEYNAMECORE (SR1399): DESIGN — the names of keys as a ring-3 program receives them, in their own no_std core

Base 5e8fc91f8 (fast-forwarded from c47135fcb, rc 0). One commit. Nothing under unaos/crates changes except, by cargo,
unaos/Cargo.lock.

## The move (out of unaos/libs/media/timeline_core/src/keys.rs at 5e8fc91f8, into unaos/libs/sys/keyname_core/src/lib.rs)
| lines | item | note |
|---|---|---|
| 40-47 | `CTRL`, `ALT`, `SHIFT`, `META` | the modifier bits |
| 49-68 | `enum Named` | |
| 70-75 | `enum Key` | not on the list, but it must move: `ring_key` returns `(Key, u8)`, the CAD program's own call |
| 436-459 | `NAMED` and its doc | |
| 527-537 | `CTRL_SHARED`, `CTRL_DIGIT`, `CTRL_EQUAL`, `CTRL_MINUS`, `CTRL_RETURN` | the chord bytes; private today, `pub` in the new crate |
| 539-555 | `ring_byte` | |
| 557-571 | `ring_key` | |

Every item moves verbatim, docs included.
- **Re-exports.** keys.rs gets `pub use keyname_core::{ALT, CTRL, META, SHIFT, Key, Named, NAMED, ring_byte, ring_key};`.
  It imports the chord bytes privately (`use keyname_core::{CTRL_SHARED, ..};`), so they stay private in
  `timeline_core::keys`, as today.
- **No other line moves.** No line of Stria, its tests, its faces or the kernel changes, because every path
  (`timeline_core::keys::ring_key` and the rest) still resolves.
- **What stays in keys.rs.** `parse_host`, `SYMS`, `appkit_name` and the rows stay; they read the items through the import.

## The crate
`keyname_core` is `#![no_std]` and `#![forbid(unsafe_code)]`, with NO dependencies and no alloc: the moved items use only
`core`. It has the palette_core shape: root workspace member, edition 2021, no features.
- **Root Cargo.toml member line:** `"unaos/libs/sys/keyname_core", # KEYNAMECORE (SR1399): the names of keys as a ring-3
  program receives them (ring byte <-> key + modifiers, the named keys' GTK / AppKit / ring names); timeline_core::keys
  re-exports it`.
- **timeline_core/Cargo.toml:** `keyname_core = { path = "../../sys/keyname_core" }`.

## The kernel closure grows by one crate
The kernel links timeline_core with `default-features = false` (feature `videoplayer`). keyname_core is a plain dependency
of timeline_core, not optional, so **keyname_core enters the kernel's dependency closure through timeline_core.** It is a
new crate there, and the bench's kernel-wall gate will see it.

Measured before, with STRIARENDER's command (`cargo tree -Zjson-target-spec --locked --manifest-path
crates/kernel/Cargo.toml -e normal --prefix none --features videoplayer --target <spec>.json | sort -u`):

| target | before | after (expected) |
|---|---|---|
| x86_64-unaos | 52 lines | 53: `+ keyname_core v0.1.0 (unaos/libs/sys/keyname_core)` |
| aarch64-unaos | 56 lines | 57: the same line |

## Locks
- The root `Cargo.lock` and `unaos/Cargo.lock` move: each gains a `keyname_core` package block, and timeline_core's
  dependencies gain `"keyname_core"`.
- No `unaos/crates/user-*` lock pins timeline_core (measured: `grep -l 'name = "timeline_core"'` matches only the two).
- Evidence: `cargo metadata --locked` rc 0 in the root, in `unaos`, in every `unaos/crates/user-*` and in the kernel, as
  STRIARENDER's locks-C2 did.

## Tests
It is a move, so everything stays byte-identical: ROWS_PIN, KEYSDEFAULT_RING_HELP, HELP_REST_FNV and every keys test
(onekeys_*, keysdefault_*).
- **Existing tests:** re-run through the re-export. They stay in timeline_core because each also reads `ROWS`,
  `parse_host` or the kernel fold's copy (`keysdefault_ring_map_is_the_fold` reads `CTRL_SHARED` through `super::*`, and
  gets it from the private import).
- **New in keyname_core:** `keynamecore_ring_round_trips`. Every byte `ring_key` names round-trips through `ring_byte`;
  each `NAMED` row's byte names that row's key; `Named(n)` is `NAMED[n].1`'s key. This states the CAD program's contract.
- **New in timeline_core keys.rs:** `keynamecore_reexports_are_the_items`, a type-identity test. It checks
  `TypeId::of::<keys::Key>() == TypeId::of::<keyname_core::Key>()` and the same for `Named`. It also binds the fn items at
  the other crate's types: `let _: fn(u8) -> Option<(keyname_core::Key, u8)> = keys::ring_key;`, and the same for
  `ring_byte`. Equal copies would fail; only the same items pass.
- **no_std:** `cargo check -p keyname_core` (it has no std feature) and `cargo check -p timeline_core
  --no-default-features`. Go-red: a planted `use std::vec::Vec;` fn in keyname_core makes the check rc 101; then it is
  restored.
- **R143:** before the commit, the timeline_core binaries that touch keys (the lib, plus tests/nosel.rs, which reads
  `keys::ROWS`) and the whole stria binaries. At this commit, the full four-crate run once, with keyname_core's tests.

## ONEFACE
No change to its counts. The registry's stria words do not include any moved name. Rule 2 scans only the Stria scope
(handlers/stria, vessels/stria-view, tools/nle, user-stria), and keyname_core is outside it. kernel_decls is unchanged
because no kernel file moves. The gate's line is to read exactly as at the base.

## Blueprint
handlers.md BP-handlers-4 (line 16), edited in place: the Stria clause gains `keyname_core` (the names of keys as a ring-3
program receives them, re-exported by timeline_core::keys). The file stays 119 lines.

## Who else links it: the bench's ring-3 CAD program
It calls `ring_key(byte) -> Option<(Key, mods)>`.
- `Key::Char(c)` with mods 0 is one character.
- `Key::Named(n)` is `NAMED.iter().find(|x| x.0 == n).1` (the GTK name).
- Anything with mods != 0 it drops.

Its events are the bytes the SYS key read hands a ring-3 program today; this crate adds no byte.

## vugface_core (read at origin/exec-rmbp-vugpattern 96c5a03cf; NOT changed: owed VUGFACE-KEYNAMES)
- **help.rs `SHORTCUTS`** ("THE key table") is help text only: it holds no names and no bytes.
- **sketch.rs:1131-1144 `FieldKey::of`** has its own copy of the names and characters:
  - The GTK names Left, Right, Home, End, Up, Down, BackSpace, Delete, Return, Escape AGREE with `NAMED`.
  - The AppKit characters U+F702 / F703 / F729 / F72B / F700 / F701 / F728 AGREE.
  - The bytes `\u{8}` BackSpace, `\n` Return and `\u{1b}` Escape AGREE.
  - Vug adds the spellings "Backspace", "KP_Enter" and `\r`.
  - **DISAGREES:** `\u{7f}` (0x7F) is Backspace in vug but Delete in `NAMED` (the kernel fold's Delete key).
- **view.rs:26-30 modifier bits DISAGREE:** vug has `MOD_SHIFT = 1`, `MOD_CONTROL = 2`, `MOD_ALT = 4`; keyname_core has
  `CTRL = 1`, `ALT = 2`, `SHIFT = 4`, `META = 8`.
