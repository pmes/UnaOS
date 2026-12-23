# AETHER-FRAME-REALM (SR1743): the design, passed, not built

A frame of another origin gets an engine of its own on a thread of its own. The page keeps a box, a picture and a mailbox. The seat's MEASURE is a PASS "as designed, built by a fresh executor", with the seven conditions below. Nothing of it is in the tree; the stopgap (SR1742, [gate.txt](gate.txt)) holds until it lands.

## What is shared today, and so why not a second set of prototypes

| shared between a page and its frames | where |
|---|---|
| interface objects and prototypes, one wrapper a node | `js/dom.rs` `iface`, `PageState::ifaces` |
| the page's own globals, `localStorage` and `fetch` among them, copied into a frame's | `js/frames.rs` `SETUP` |
| the page's identity: address, content policy, cookies, storage, history, import map, event queue | one `PageState`, one `security` context |

A second set of prototypes cures the first line only. The Function constructor is per realm already; it is reached through these.

A thread, because the swap of per-engine state (`js/mod.rs` `Realm`, SR1204 to SR1233) does not cover every store. These stay per thread, read from their `thread_local!` blocks and `realm_swap`: `css/mod.rs`, `fonts/*`, `images/mod.rs`, `js/history.rs`, `security/mod.rs`, `js/window.rs`, `js/selection.rs`, `js/stylesheets.rs`, `js/timeline.rs`, `layout/mod.rs`, `render/*`, `storage/mod.rs`, `media/tracks.rs`, `media/mse.rs`. Dedicated workers already live on threads (`workers/dedicated.rs`).

## What it costs, measured

A 300 x 250 page of one line and a script, DEBUG build, load about 6, one run ([frame-realm-cost.rs](frame-realm-cost.rs), an integration test of Aether's when put into its `tests/`):

| | time | memory |
|---|---|---|
| one more engine, on the page's thread | 460 ms (453 to 465) | 17.8 MB |
| one more engine, on its own thread | 474 ms (433 to 490) | 20.2 MB |
| the first engine of the process | 654 ms | 48.6 MB resident in all |
| a page of ten frames as they are today | 747 ms | 23.6 MB for the ten |

A release build was not measured.

## How

1. `src/remote_frame.rs`: the thread; its engine is loaded with the frame's address, its size, and its sandbox as the document's own (`security/` knows a sandboxed document as opaque). To it: input, focus, size, navigation, messages. From it: a picture, `load`, messages, the cursor, a wheel it did not use.
2. `src/frames.rs`: a context is local or remote. The picture goes in by `set_child_surface`.
3. `js/frames.rs`: for a remote context both sides get the cross-origin window object there is (`xo_of`: postMessage, closed, length, location to write, focus, blur, close), backed by the mailbox. `contentDocument` is null. Messages go as workers' do: `__msg_pack` and the process-wide port registry (`js/ports.rs`), so a MessagePort crosses too.
4. Same origin, then another, then back: each step ends the old document. The window object the page holds stays the same. A frame that goes to `about:blank` takes the SENDER's origin; `navigate_now` gives it the parent's today.
5. A same-origin frame stays in the page's engine, gets a clean global, and its handlers and `javascript:` links run in its own realm.
6. The stopgap comes out in the commit whose tests show the escapes closed.

Lost, by name: two frames of the same other site cannot script each other; a frame of the page's origin inside another site's frame counts as foreign.

My estimate is about 1,000 lines with the tests, in three commits: the engine and its picture; windows and messages; clean globals and the stopgap out.

## The seat's conditions, which the builder inherits

1. **R104, the UnaOS face.** Read for this: `unaos/crates/user-aether` links no `js_core`, names no iframe or script, and is single-threaded by its own comments (`src/net.rs` 124, `src/style.rs` 268). So it runs no script and has neither the escape nor the gate. The ledger row says so; the day it runs scripts it takes the gate first, and this design when it has threads.
2. **The cap of 8** is a named constant with a console line when it is hit. Release-build time and memory a frame are measured before the first commit and stated in for-peter.md.
3. **The mailbox is the only road** between the two engines: no shared node, wrapper, `PageState`, or store or cache keyed by ids blind to origin. The record names each per-thread store above with why it cannot be reached across, and lists every process-wide registry (the port registry, blob addresses, any image or font cache shared by threads) with what a hostile frame could read or use up through it. Two to begin with: `api/blobstore` resolves a `blob:` address for a navigation without asking the origin (`resolve(url, None)`), and `js/broadcast.rs` inboxes are found by a serial number.
4. **The frame acts under its own origin** for cookies, storage, fetch and content policy; a sandboxed one under an opaque origin.
5. **It fails closed.** A thread that cannot start, that panics, or is over the cap leaves a frame painted without script, and a panic there never takes the page down: a test.
6. **Changes of behaviour are named first.** `about:blank` taking the sender's origin and the clean global of same-origin frames: every pin that turns is named old -> new before it is turned.
7. **The stopgap leaves only** in the commit whose tests show the four escapes closed.

## The tests to write

The four forms of the escape; prototypes written both ways; the page's global; storage, cookie and fetch under the frame's own origin; a frame in a frame of a third origin; the navigation round trip with a timer of the old document; postMessage both ways with a port, source and origin right; a frame that loops for ever does not stop the page; a frame removed while its thread works; ten frames and the cap; the frame's picture equal to a page's to the byte (`tests/frame_values.rs` has the shape).

Not before it: AETHER-FRAME-CORS (a frame's document is fetched as data, so most other sites' pages do not come at all). Curing that first would fill pages with frames that do nothing.
