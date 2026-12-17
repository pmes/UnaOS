# MATRIX-SCROLL-BOUND (LEDGER SR1545): a scroll frame's bound pinned by counts, its time a printed measure

MEASURE: PASS — a time bound that failed under load (2.049 ms against 2 ms) measured alone and under load, and made a
measure of work, not of the box.

`handlers/matrix/tests/thumb_service.rs` `finderthumbs_scroll_5000_photos` asserted that the face's frame of asks stays
under 2 ms; a full run on a loaded box measured 2.049 ms and went red. What the bound protects is a property of the
WORK: a scroll frame asks for a bounded number of thumbs and decodes nothing itself (the worker does). Pinned now:

- `most_asks <= visible`: a frame asks at most the viewport's rows (30 of 30 measured).
- With the worker paused, 150 ms of rested frames: the asks are made (`wanted() > 0`), every frame shows nothing, and the
  service has run nothing and started nothing (`(runs, started) == (0, 0)`): a frame of asks decodes nothing itself.
- The longest frame is printed, never asserted: alone 1.17 ms (logs/sr1545-scroll-alone.txt); under load (four busy loops
  on the four cores, load average 5.19, the test binary run directly) 0.645 ms, the counts green
  (logs/sr1545-scroll-loaded.txt). The time moves with the box; the counts do not.

Go-reds, each alone in the product, restored sha256-identical: usage_core `browse::asks` over every row instead of the
viewport's (64 asks over 30 rows: red); the client's `preview` counting a run on the frame's own path (180 runs while the
worker was paused: red). No product code changed; the 2 ms figure was not widened.
