# For the bench, from the file window (SR1831 to SR1834)

Read at bbb97fb2d, in the cloud container, 2026-12-23. Nothing here was changed; the first three are quartzite's.

1. **A notch of a mouse's wheel is 3 pixels on the bus.** libs/quartzite/src/platforms/gtk/wire.rs:39 multiplies GTK's 1.0 a notch by 3, as it does
   a touchpad's pixels; the AppKit side does the same (platforms/macos/image_view.rs:238). Matrix now takes exactly 3.0 for a notch and moves a
   row of pictures, or three of the list. A touchpad that says exactly 1.0 is taken for a notch too. A message that says which it was would
   end the guess; what the other windows do with the 3 pixels was not looked at.
2. **A Surface that begins to listen should ask for its picture.** libs/quartzite/src/platforms/gtk/image_view.rs:128 subscribes when GTK builds it; a
   blit sent before is lost, and the window is white until something moves. It could fire the `SurfaceResend` it already fires after a lag
   (:172). `matrix-view` sends its picture again for ten seconds instead.
3. **A Surface should say when its window is hidden or loses the focus** (with SURFACE-LEAVE, SR1829). Until then `matrix::fresh` looks on: 49 lstat
   and 0.21 ms of processor every 2 s.
4. **The UnaOS face of the window** (BROWSER-CARD-UNA) has more to answer than SR1829's note says: `window::Files` gained `open` and `heard`, `reveal` takes
   the mode, and `Files` is a `fresh::Changes` too: one question, "what changed since". `None` for ever is a right answer to start with. On UnaFS the
   volume can answer it (need 5 in ../thumbcards/unafs-needs.md). `Previews::size` and `Previews::ahead` have defaults.
5. **Who opens a file is one function now**, `usage_core::card::opener_of`. `matrix::ignite` still asks Facet alone (finder.rs `facet_delegation`), and the
   kernel's Quarry has its own table (quarry/openers.rs). `matrix-view` has a bus of its own, so nobody answers there yet.
6. **Drawing a name never seen before costs 0.1 to 0.2 ms** (text_host's shaping). A window of 1920 x 1000 can meet 153 of them in one frame of a fling:
   25 ms at most here.
7. **`deps` still says 37**, thiserror 2.0.23 among them, as before this arc.
8. **Not compiled here:** the kernel and the ring-3 programs. None of them links usage_core or thumb_core; gneiss_pal is a host library.
