# Pages inside pages: what is different now

Many web pages show another page in a frame: a video, a map, a payment form, an advertisement, a comment box.

## What you will see

- **They are there.** Before, a frame from another site stayed empty almost always. Now it is fetched the way a browser fetches it,
  and it runs.
- **You can use them.** You can click, type, choose links, and see the cursor and the caret in a frame. Before, a frame was a picture.
- **The wheel and the keys do the right thing.** A frame that can scroll scrolls; when it is at its end, the page goes on. Tab goes
  into a frame, through it, and out at the other side.

## What keeps you safe

- A frame from another site runs apart from the page, in an engine of its own. It cannot read the page, its cookies or what you type
  there, and the page cannot read the frame. We tried eighteen ways out and twelve ways in.
- A frame cannot take your keys. It has them after you click or Tab into it. From then on it may keep them until you click elsewhere,
  or hand them to another frame or to the page, as in Chromium.
- A page from the internet cannot show your router, your printer or anything else on your own network in a frame.
- A frame cannot scroll the page, and a frame that hangs does not hang the page.
- It is a wall inside one program. It holds against a page's script, not against a fault in Aether itself.

## What it costs

- Each frame from another site: about 90 milliseconds to start and 19.7 megabytes, in a normal build on a quiet machine.
- At most eight such frames run on a page. The ninth and later ones are shown but run nothing. At most 128 frames are shown at all.
- Frames from the page's own site cost less: ten small ones about 1 megabyte, ten long articles about 30.

## What does not work yet

- Selecting and copying text in a frame of the page's own site. In a frame from another site you can select, but not yet copy.
- Sound and video in a frame from another site.
- A form in a frame that sends its data by POST, and a link in a frame that opens a new window. Both are refused with a line in the
  console.
- A script in a frame of the page's own site cannot ask where its elements are, so some pages of that kind will look or act wrong.
- Scrollbars, smooth scrolling and touch in frames.
- A page on your home network that has a name cannot show another device there in a frame. Chromium would ask you; Aether refuses.
- Pictures and style sheets still send every cookie to every site, on every page. That is older than this work, and it matters for
  your privacy.

Nothing of this has been tried on a real machine by a person yet. All of it was tested by program, against what Chromium 158 does.
