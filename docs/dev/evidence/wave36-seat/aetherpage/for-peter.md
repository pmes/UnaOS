# Copy buttons, tabs in the background, and pages that look for your devices

## What works now

- **The "copy" buttons on web pages copy.** Most of them did nothing here. They work as in Chromium: only when you have just pressed or
  typed in that page, and only from the tab in front. A password is never copied this way.
- **A tab behind another one knows it, and rests.** Pages in the background ran at full speed. Now their timers run once a second and
  their animations stop, unless the page is playing sound. When you come back, you go on typing where you were.
- **A page reacts when you press**, and not only when you let go. Some pages did nothing for that reason.
- **You are told when a page looks for your own devices.** A page from the internet cannot reach your computer or your home network. If
  one tries, that was silent, and the page was simply broken. Now a line at the bottom says so for eight seconds, once for each page,
  and the page's information says it for as long as the page is open.

## For you to decide

The words in that line are mine. They are in one place and easy to change:

- "This page tried to reach a program on this computer. Aether did not let it."
- "This page tried to reach a device on your home network. Aether did not let it."
- "This page tried to reach this computer and your home network. Aether did not let it."

The page's address is left out on purpose: a page can choose its own names, and could write something false into that line.

## Good to know

- An advertisement or another page shown inside a page can put text on your clipboard with its own copy command, after you click in it.
  It is the same in Chromium; I followed it.
- "Cut" buttons still do nothing.

## What does not work yet

Not begun: forms and new windows from a page inside a page, boxes and hover there, and what a page's helpers send with their requests.

Nobody has tried any of this by hand on a real machine. It was tested by program against what Chromium 158 does, except that a page
playing sound keeps its speed: that comes from Chromium's documentation.
