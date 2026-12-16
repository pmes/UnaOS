# KEYNAMECORE (SR1399): the move is a move

The move was done by move.py, run once on timeline_core/src/keys.rs at 5e8fc91f8.

**`diff <keys.rs at 5e8fc91f8> <keys.rs after>`** has exactly four hunks:
- `40,74c40,44`: the modifier bits, `Named` and `Key` out; the re-export / import block in;
- `438,460d407`: `NAMED` and its doc out;
- `527,572d473`: the chord bytes, `ring_byte` and `ring_key` out;
- `1661a1563,1584`: the new `keynamecore_tests` block appended.

That is 104 lines removed and 27 added. No other line of keys.rs moved, so `ROWS`, every pin (ROWS_PIN,
KEYSDEFAULT_RING_HELP, HELP_REST_FNV, RING_UNREACHED_PIN) and every `onekeys_*` / `keysdefault_*` test body are
byte-identical.

**keyname_core/src/lib.rs holds the moved lines verbatim.** It has the 97 non-blank lines of the three ranges in their
order (a script compared them line by line: equal). The one change is `const CTRL_` -> `pub const CTRL_` on the five chord
bytes: they were private in keys.rs, and keys.rs now imports `CTRL_SHARED` privately (`#[cfg(test)]`: only
`keysdefault_ring_map_is_the_fold` reads it), so `timeline_core::keys` exposes exactly what it exposed before.
