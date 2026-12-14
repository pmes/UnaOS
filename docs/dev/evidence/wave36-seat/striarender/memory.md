# STRIARENDER — memory (what the renderer holds, counted against the caller's Budget)

Counted: source pictures (`Picture::bytes`) held by runs (peeked, last, the back cache), raster RGBA working buffers,
reversed-sound windows. NOT counted: file bytes and decoder reference frames (the source's). The face passes
`Budget::bytes(window - image - source reserve)`. The host passes `Budget::UNBOUNDED`.

Worked case: a 3-track 1080p timeline (V1 + V2 opacity + V3 stack, a transition on V3; A1 + A2). The worst step holds 4
runs (`SLOTS` = 2 + `STACK_UNDER` 2).

| item | 1920x1080 raster | 640x360 preview raster |
|---|---|---|
| runs: 4 x (peeked + last) I420 pictures, 3,110,400 B each | 24,883,200 B | 24,883,200 B |
| working RGBA: own frame, outgoing (mixed in place), one stack layer | 24,883,200 B | 2,764,800 B |
| sound: chunk 1024 frames x 2 ch f32 per slot, 4 slots, sinc spans, the i64 acc | under 0.1 MiB | same |
| **forward peak** | **47.5 MiB** (before decoder reference frames) | **26.4 MiB** |
| back cache (reverse), 16 pictures | 49,766,400 B as I420 (depth clamped to the budget) | same |

Inside the budget: a step's top picture that does not fit is `Error::Room { what: "picture" }`. A live face is refused
by name, top layer first shown: first the stack layers (`stack`), then the mix (`transition` / `opacity`), and the
picture is shown without them. Offline (`render_all`, the export) any such drop is `Error::Room`. The reverse cache
depth is min(16, free / picture bytes); a shallower cache refills more often and never changes a pixel; depth 0 is
`Error::Room { what: "reverse" }`. A reversed sound layer reads windows of `free / (channels x 4)` frames; 0 is
`Error::Room { what: "reverse sound" }`.
