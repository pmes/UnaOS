# keyname_core: a shared-vocabulary change (VUGFACE-KEYNAMES, for the bench)

1. `NAMED` gains a 16th row, `(Tab, "Tab", None, None)`, and `Named::Tab` as the LAST variant, so every earlier variant keeps its discriminant (the kernel Player's compile-time `Named as u8` tie in `video/vplay.rs` is unchanged); the Page rows gain AppKit's `NSPageUpFunctionKey` U+F72C and `NSPageDownFunctionKey` U+F72D (AppKit column only).
2. No ring byte moves: `tests/round_trip.rs` `keynamecore_new_rows_move_no_ring_byte` pins all 140 `ring_key` answers as they were at 493947db6, Tab has no byte with any modifier, and 0x09 (Ctrl+i, suppressed by the fold) still names nothing; go-red: Tab given 0x09 fails at "byte 0x09".
3. Users: timeline_core's re-export pin `keynamecore_reexports_are_the_items` states the table's length (15 -> 16, its only edit); Stria's entry passes AppKit Page_Up/Page_Down to `caret_key`, which answers None for them, as it did for the unnamed characters before.
