# SIZECURE: the cloud's share of the reader faults SIZEREAD found, cured

What was wrong is in `docs/dev/evidence/wave36-seat/sizeread/README.md`; this file holds what each cure asks, of what, and before what.
Built on 7ae9afc89 (the cloud trunk c8dbf26a0 merged). Every cure's go-red is in `gored.txt`: the one line of the cure taken out, the
named test seen red, the file put back and compared byte for byte.

| row | place | the number of the file | what it is held to now | asked before | tests |
|---|---|---|---|---|---|
| SR2077 | thumb_core strip.rs `window` | the rate a sound says | `strip::MAX_RATE`, 768,000: past it the windows are shorter in time, 192,000 frames each | the window's buffer | a_window_is_held_to_its_bytes, a_strip_is_drawn_at_any_rate |
| SR2078 | aether net/mod.rs `body_within`, for `network_document`, `post_document_from`, `text_of`, `fetch_bytes_p` | the length a server states, or none | `MAX_BODY`, 10 MiB as before | a stated length before the first byte; every piece before it is kept (a piece is 16 KiB decoded, 16 wait in the channel) | sizes_net.rs, 9 |

## Who asks again, and where the answer is kept

- SR2077: Matrix redraws thumbnails; `thumb_core::Cache` keeps every answer, a refusal too, by the file's identity (cache.rs
  `NOTHING_BYTES`), so a file is read once until its contents change.
- SR2078: a page asks for each of its sheets, scripts and fonts once a load, and never again at a redraw (the loader's deduplication);
  only a person's reload asks again, and each refusal then costs 10 MiB at most. Nothing is remembered between loads: what a server
  answers next is not known from what it answered last.

## Seen in Aether and not cured here

- SR2079, `handlers/aether/src/api/fetch.rs` with `js/net.rs`: the page's own `fetch()` streams its answer piece by piece and keeps none
  itself (a body checked by `integrity`, and a synchronous request, stop at 64 MiB as they come: right). But the queue to the page
  (`NetState::new`, a std `channel()`) has no bound and nothing waits for the reader: an endless answer that the page never reads took
  192 MiB in under a second. Test: `handlers/aether/tests/sizes_fetch.rs`, ignored, with a control.
- The cap of 10 MiB is what it was. A whole Chinese or Japanese font can be larger; the cap is Aether's to set, not this cure's.
