# SIZECURE: the cloud's share of the reader faults SIZEREAD found, cured

What was wrong is in `docs/dev/evidence/wave36-seat/sizeread/README.md`; this file holds what each cure asks, of what, and before what.
Built on 7ae9afc89 (the cloud trunk c8dbf26a0 merged). Every cure's go-red is in `gored.txt`: the one line of the cure taken out, the
named test seen red, the file put back and compared byte for byte.

| row | place | the number of the file | what it is held to now | asked before | tests |
|---|---|---|---|---|---|
| SR2077 | thumb_core strip.rs `window` | the rate a sound says | `strip::MAX_RATE`, 768,000: past it the windows are shorter in time, 192,000 frames each | the window's buffer | a_window_is_held_to_its_bytes, a_strip_is_drawn_at_any_rate |

## Who asks again, and where the answer is kept

- SR2077: Matrix redraws thumbnails; `thumb_core::Cache` keeps every answer, a refusal too, by the file's identity (cache.rs
  `NOTHING_BYTES`), so a file is read once until its contents change.
