# Pages inside pages: what you type shows, and a hole is closed for now

This follows [the photo and picture notes](../aetherimg/for-peter.md).

## What is new

- **Forms inside a frame are drawn.** Many sites put a small page inside the page: a comment box, a sign-in form. What was typed or ticked there did not show in Aether. Now it does, exactly as Chromium shows it.
- **Half-loaded photos show more.** One common kind of JPEG arrives in passes, blurry first, then sharper. When the file is cut off at six tenths, 81 % of the picture is now right; it was 66 %. That is the same as Chromium.
- **Our two picture-checking tools** no longer use an outside library.

## A security hole, closed with a stopgap

While fixing the forms I found that a page inside a page could take over the page around it. An advert, for example, could have read and changed everything on the site showing it. It has been like this since frames were first built. As far as I can tell, Aether is the only place it exists; the browser on UnaOS itself runs no scripts.

For now, Aether **does not run scripts in a frame that comes from another site**. The frame is still drawn, and the console says why it does nothing. Five smaller leaks between a page and its frames are cured for good.

**What stops working:** embedded widgets from other sites, such as maps, players or comment boxes. In practice little changes today, because Aether could not load most of them anyway. That is an older fault, and it should stay until the real fix is in.

**The real fix** gives each such frame its own separate browser engine. The design is done and approved, and someone else builds it next. It costs memory: about 20 MB for each frame in a test build. The figures for a normal build come with the fix. At most eight frames in a page will get one.

## Not done

- **You still cannot click into a frame.** You can type there only if the page puts the cursor there itself. The design is approved, and comes with or after the real fix.
- **Frames do not scroll.**
- **Some AVIF photos' wide colours**, and the colours of the quick first picture of a camera's JPEG, are as they were.
- **The list of what the file browser's thumbnail cards show** for each kind of file was not started.
