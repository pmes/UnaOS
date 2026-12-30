# New tabs, and ways a web page could learn what it should not

## What works now

- **A link that asks for a new tab opens one.** Until now it replaced the page you were reading. The middle mouse button and Ctrl (Command
  on a Mac) open a link in a tab behind the page, with Shift in front. The new tab stands beside the page it came from, and closing it
  brings you back there.
- **A page cannot open windows on its own.** It may open one tab for each click or key press of yours, within five seconds, and none
  while it is behind another tab. This holds for advertisements shown inside a page too.

## What was open and is closed

- **Any web page could read files on this computer if it knew where they were.** JSON files whole, pictures by their pixels, and it
  could tell whether any other file exists. Open since 5 October 2026.
- **A page could read parts of another site's text** by loading it as a program and reading the error.
- **An advertisement inside a page could read the whole address of that page**, with everything after the question mark.
- **A web page could make the player open a film on this computer** and look at its pictures, and could tell which other files are
  there. It could also learn the name of your home folder from the player's error.
- **A web page could read any picture or film of another site**, as you see it when you are signed in there.
- **A file that someone else put on a site you use could act as you there**, when the site had asked the browser to keep it apart.
- **When a page did not load, the page that says so could run a program** that was hidden in the address.

These were found by a second check of the browser against the standard. Nobody is known to have used them.

## For you to decide

One new line can appear at the bottom of the window, once for each page. The words are mine and are in one place:

- "This page tried to open a window. Aether did not let it."

## What you may notice

- "Sign in with ..." windows of other companies open, but the page that opened them does not hear the answer, so some sign-ins do not
  finish.
- A page that opens an empty window and writes into it, as some do for printing, shows you nothing.
- Some windows of advertisements in locked frames are refused, where Chromium opens them locked.
- A link that runs a script or shows data made by the page itself opens nothing when it asks for a new tab.
- A page that edits pictures from another site may say that it cannot read them, also where that site allows it. Chromium asks the
  other site; Aether does not do that yet.
- A page can take the tab only to web addresses. Chromium also lets it show data that the page itself made.
- Shift and a click give a tab, not a second window. Aether has one window.

## What does not work yet

- A form inside a page inside a page cannot send its contents (only searches work). This is designed and agreed, not built.
- A page that calls itself without end can still end the whole program in a test build. In the build you use it did not. The cure is
  written and not in yet.
- Seven more findings of the second check wait for their cure. They are smaller; the list is in the security document.

Nobody has tried any of this by hand on a real machine. It was tested by program against what Chromium 158 does.
