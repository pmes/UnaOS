# matrixbus: the designs of items 1, 2 and 3 (8ea829f21, nothing written yet)

NEEDS A GRANT (items 2 and 3 only). The brief asks for two new facts ON THE BUS and forbids touching `bandy`. The bus's one
message type is `bandy::SMessage` (libs/bandy/src/signals.rs), so neither can be done as briefed without it. Asked for:
two variants APPENDED to `SMessage`, their numbers added to `surface()` / `surface_mut()` where they carry one, and their
golden lines in libs/bandy/tests/{smessage_kats.rs, gtk_wire.rs}. No existing variant, field or golden changes.
The kernel does not link bandy (unaos/crates/kernel/Cargo.toml names it in comments only); unafs (std feature) and tools/unafs do.
Refused: item 1 is built alone, 2 and 3 go to for-bench.md as owed. Not proposed: a second channel inside Quartzite beside
the bus, or a made-up BrowserMouseMove(-1, -1); both would be a way round the rule.

ALIGN
(a) CODEX: Matrix = Files; Quartzite is the host's face library. R140, R144.
(b) BP-shape-2 / BP-handlers-4 / R104: what a window DOES when it is left, hidden or shown again is usage_core's (no_std:
`Window`, `fresh::Changes`), for matrix's face.rs (host) and the UnaOS pane (owed BROWSER-CARD-UNA). Outside the core, each a
platform arm: GTK's controllers and window state in gtk/image_view.rs, the message pure in gtk/wire.rs, face.rs's reading.
(c) Kept: BP-shape-2, -10 (no dependency), BP-handlers-1, -2, -4. (d) LAWS 3, 5; R131.

## 1. SURFACE-RESEND
`bootstrap_image_surface_held` subscribes when GTK builds the surface. Straight after `synapse.subscribe()` it fires the
`SurfaceResend { url }` it already fires after a lag. Either order is covered: a sender already listening answers; one that
begins later sends its first picture to a surface that hears it. A Surface rebuilt by `apply_face` gets its picture too.
Who answers today: aether-shell (its engine's frame, whole), vug-view, matrix. stria-view and sonde do not read it: nothing
changes for them. aether-shell may so send one frame more at its start.
AppKit's surface has the same place (macos/image_view.rs:944) and the same one line; no Apple target is installed here, so it
is written only if you say so, else owed by name: SURFACE-RESEND-MAC.
matrix-view: the ten-second `slow`/`young` clock goes. The test `a_surface_that_listens_late_is_not_left_blank` pins the
clock; it turns: the late listener asks, as the Surface now does, and gets exactly one picture. The Xvfb test's first step
(grey, not white, with nobody touching it) is the real proof; it is run with the clock gone.
Whether anything else leant on the once-a-second waking is looked at first: `waits()` already covers the looker's finds
only when the loop asks again, so one slow tick that only re-asks `waits()` stays.

## 2. SURFACE-LEAVE
`SurfaceState { url, shown, focused, pointer }`: the whole state at every change, so one lost message is put right by the next.
Said once when the surface begins to listen, then only on a change.
GTK: `pointer` by the motion controller's enter / leave; `focused` by the window's `is-active`; `shown` by map / unmap and the
toplevel's MINIMIZED and SUSPENDED states. What Xvfb without a window manager can show of those is measured, and what it
cannot is said.
Core: `Window::left()` exists and is called on `pointer: false` or `focused: false`: the card goes at once. LINGER_MS stays, for
a surface that cannot say. `Changes::looking(bool)`, default nothing: the host's looker stops while `shown` is false and
looks ONCE at once on return. A window beside another, seen but not focused, goes on being kept true: hidden stops it, not
focus. Tests: counted looks while hidden 0, on return one round; a file changed while hidden is seen on return.

## 3. WHEEL-NOTCH
`SurfaceNotch { dx, dy, surface }`, in notches, fired by `scroll_wire`'s caller just BEFORE the `BrowserScroll` of the same
turn when GTK's unit is `Wheel`. `BrowserScroll` stays byte for byte what it is, for everyone.
Why not a field on BrowserScroll: it is a tuple whose third field is left out when 0, so a fourth could not be told from it,
and every reader's pattern (stria, vug-view, facet-view, aether-shell) would have to be edited.
Matrix: a notch moves a row, and the one scroll that follows it is skipped; a scroll with none before it is pixels, 3.0 included.
Two and a half notches of a fine wheel add up. The others: aether-shell's coordinator passes on only what it lists, so its
summing of adjacent scrolls is untouched; the rest have a `_` arm. Pinned: the golden scroll lines unchanged, aether-shell's
coalesce shape, vug-view's `input` false for both new messages. `SurfaceState` and `SurfaceNotch` on AppKit: owed SURFACE-LEAVE-MAC, WHEEL-NOTCH-MAC.

Order: SR1835 item 1, SR1836 item 2, SR1837 item 3. Files outside the above: none.

## The seat's verdict on items 1 to 3
MEASURE: PASS for item 1; the pin `a_surface_that_listens_late_is_not_left_blank` may turn: exactly one picture, and at most one extra frame for aether-shell.
Items 2 and 3 are sound as designed but wait: a change to bandy needs Peter. They come last, in commits of their own, only on his yes.
